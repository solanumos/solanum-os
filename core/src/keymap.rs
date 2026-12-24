use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use solanum_common::run::{Limit, Output};
use solanum_common::words::t;

use crate::bootimage::{self, Problem};
use crate::commands;
use crate::disk::said;
use crate::hands::Hands;
use crate::luks::{Command, Input};
use crate::places::Places;
use crate::runs::Runs;
use crate::texts::{self, LAYOUT, OPTIONS, VARIANT};

pub const LOADER: &str = "usr/bin/setupcon";
pub const SPLASH: &str = "etc/default/keyboard";
const LOADS: &str = "loadkeys ";
const PLACE: &str = "/etc/console-setup/";
const ALTGR: &str = "AltGr";
const LONGEST: u64 = 20;
const PLAIN: &str = "plain";
const MODIFIERS: [&str; 8] = [
    "shift", "altgr", "control", "alt", "shiftl", "shiftr", "ctrll", "ctrlr",
];
const LOCK: &str = "_Lock";
const SHIFT: usize = 1;
const SPACE: u16 = 57;
const TABLES: usize = 1 << MODIFIERS.len();
const LEVELS: usize = 4;
const OTHERS: usize = 0b11_0000;
const LETTER: char = 'e';
const USUAL: &str = "us";
const SWITCH: &str = "grp:";
const MUTE: &str = "Your keyboard's layout, %s, can't type English letters, so nobody could type the disk password at the start. Put us before it in /etc/default/keyboard, as in %s";
const SWITCHED: &str = "Your keyboard starts on the layout %s, which can't type English letters: at the start, switch to another before you type the disk password. Or put us first in /etc/default/keyboard, as in %s";
const STUCK: &str = "Your keyboard starts on the layout %s, which can't type English letters, and where the console asks for the disk password no key switches to another, so nobody could type it. Put us first in /etc/default/keyboard, as in %s";
const SAVES: &str = "setupcon";
const READS: &str = r#"
unset XKBMODEL XKBLAYOUT XKBVARIANT XKBOPTIONS XKBRULES BACKSPACE KMAP CHARMAP
for file in "$1" "$2"; do
  if [ -e "$file" ]; then
    . "$file"
  fi
done >/dev/null
[ -f "$KMAP" ] || KMAP=
printf '%s="%s"\n' XKBMODEL "$XKBMODEL" XKBLAYOUT "$XKBLAYOUT" XKBVARIANT "$XKBVARIANT" \
  XKBOPTIONS "$XKBOPTIONS" XKBRULES "$XKBRULES" BACKSPACE "$BACKSPACE" KMAP "$KMAP" CHARMAP "$CHARMAP"
echo read through
"#;
const LAST: &str = "read through\n";
const WITHOUT_ALTGR: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Yours {
    pub written: String,
    pub settings: String,
    pub console: bool,
}

impl Yours {
    pub fn chosen(&self) -> bool {
        !texts::layouts(&self.settings).is_empty()
    }
}

type Tables<'a> = BTreeMap<(usize, u16), &'a str>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keymap {
    keys: BTreeMap<(usize, u16), String>,
    behind: bool,
    switches: bool,
}

fn modifier(name: &str) -> Option<usize> {
    let at = MODIFIERS.iter().position(|one| *one == name)?;
    Some(1 << at)
}

fn table(names: &str) -> Option<usize> {
    let mut names = names.split_whitespace().filter(|name| *name != PLAIN);
    names.try_fold(0, |table, name| Some(table | modifier(name)?))
}

fn turned(symbol: &str) -> Option<usize> {
    let name = symbol.strip_suffix(LOCK).unwrap_or(symbol);
    modifier(&name.to_ascii_lowercase())
}

fn switches(all: &Tables) -> bool {
    let (mut seen, mut left) = (BTreeSet::from([0]), vec![0]);
    while let Some(table) = left.pop() {
        let other = table & OTHERS != 0 && table & !OTHERS < LEVELS;
        for ((_, code), symbol) in all.range((table, 0)..(table + 1, 0)) {
            if other && letter(symbol) == Some(LETTER) {
                return true;
            }
            let moved = *code == SPACE && table & SHIFT != 0;
            if let Some(modifier) = turned(symbol).filter(|_| !moved) {
                if seen.insert(table ^ modifier) {
                    left.push(table ^ modifier);
                }
            }
        }
    }
    false
}

fn letter(symbol: &str) -> Option<char> {
    let code = symbol.trim_start_matches('+').strip_prefix("U+")?;
    char::from_u32(u32::from_str_radix(code, 16).ok()?)
}

impl Keymap {
    pub fn parse(text: &str) -> Keymap {
        let mut all = Tables::new();
        for line in text.lines() {
            let Some((key, symbols)) = line.split_once('=') else {
                continue;
            };
            let Some((names, code)) = key.split_once("keycode ") else {
                continue;
            };
            let (Ok(code), Some(first)) = (code.trim().parse(), table(names)) else {
                continue;
            };
            let count = match names.trim().is_empty() {
                true => TABLES,
                false => 1,
            };
            for (at, symbol) in symbols.split_whitespace().take(count).enumerate() {
                all.insert((first + at, code), symbol);
            }
        }
        let behind = all.values().any(|symbol| letter(symbol) == Some(LETTER));
        let switches = switches(&all);
        let first = all.range(..(LEVELS, 0));
        Keymap {
            keys: first
                .map(|(at, symbol)| (*at, symbol.to_string()))
                .collect(),
            behind,
            switches,
        }
    }

    pub fn types(&self, wanted: char) -> bool {
        let altgr = self.keys.values().any(|symbol| symbol == ALTGR);
        self.keys.iter().any(|((level, _), symbol)| {
            (altgr || *level < WITHOUT_ALTGR) && letter(symbol) == Some(wanted)
        })
    }

    pub fn starts_english(&self) -> bool {
        self.types(LETTER)
    }

    pub fn lacks(&self, text: &str) -> Option<char> {
        text.chars().find(|letter| !self.types(*letter))
    }
}

fn backspace(keyboard: &str) -> &'static str {
    match texts::value(keyboard, "BACKSPACE") {
        "bs" => "bs",
        _ => "del",
    }
}

pub fn make(keyboard: &str) -> Command {
    let given = |key: &str, otherwise: &str| match texts::value(keyboard, key) {
        "" => otherwise.to_string(),
        value => value.to_string(),
    };
    let args = vec![
        "-backspace".to_string(),
        backspace(keyboard).to_string(),
        "-model".to_string(),
        given("XKBMODEL", "pc105"),
        given("XKBLAYOUT", ""),
        given("XKBVARIANT", ""),
        given("XKBOPTIONS", ""),
    ];
    Command {
        program: commands::MAKES_KEYMAPS,
        args,
        input: Input::Nothing,
    }
}

fn whole(output: &Output, layout: &str) -> Result<String, String> {
    let failed = |why: &str| {
        let words = "The keyboard layout %s can't be made ready for the start: %s";
        t(words, &[&layout, &why])
    };
    if !output.ok() {
        let errors = output.errors();
        return Err(failed(errors.trim().lines().last().unwrap_or_default()));
    }
    let text = output.text();
    match Keymap::parse(&text) == Keymap::default() {
        true => Err(failed(&t("its keymap is empty", &[]))),
        false => Ok(text),
    }
}

pub fn made(hands: &mut dyn Hands, id: &str) -> Result<String, String> {
    let command = commands::make_keymap(&texts::keyboard(id));
    whole(&hands.run(&command, None, &mut |_| {})?, id)
}

pub fn of(hands: &mut dyn Hands, id: &str) -> Result<Keymap, String> {
    made(hands, id).map(|text| Keymap::parse(&text))
}

pub fn written(places: &Places) -> Result<String, String> {
    let place = places.keyboard();
    match fs::read(&place) {
        Ok(data) => Ok(String::from_utf8_lossy(&data).into_owned()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(t("Can't read %s: %s", &[&place.display(), &error])),
    }
}

fn sourced(places: &Places) -> Result<String, String> {
    let failed = |why: &str| t("Your keyboard's settings can't be read: %s", &[&why]);
    let path = |path: PathBuf| path.to_string_lossy().into_owned();
    let (console, keyboard) = (path(places.console()), path(places.keyboard()));
    let output = Limit::secs(LONGEST)
        .english()
        .capture("sh", &["-c", READS, "sh", &console, &keyboard])
        .map_err(|error| failed(&error.to_string()))?;
    if !output.ok() {
        return Err(failed(&said(&output)));
    }
    let early = "a line of %s or %s ends them early, such as exit";
    let text = output.text();
    let settings = text.strip_suffix(LAST).map(str::to_string);
    settings.ok_or_else(|| failed(&t(early, &[&keyboard, &console])))
}

pub fn settings(places: &Places) -> Result<String, String> {
    match written(places)?.is_empty() {
        true => Ok(sourced(places).unwrap_or_default()),
        false => sourced(places),
    }
}

pub fn yours(places: &Places) -> Result<Yours, String> {
    let (written, settings) = (written(places)?, settings(places)?);
    let value = |key: &str| texts::value(&settings, key);
    let unicode = value("CHARMAP") == "UTF-8";
    let console = unicode && value("KMAP").is_empty() && value("XKBRULES").is_empty();
    Ok(Yours {
        written,
        settings,
        console,
    })
}

fn plain(value: &str) -> bool {
    let fits = |letter: char| letter.is_ascii_alphanumeric() || "_-,()".contains(letter);
    value.chars().all(fits)
}

fn lines<'a>(read: &[(&str, &'a str)], key: &str) -> Vec<&'a str> {
    let ours = read.iter().filter(|(name, _)| *name == key);
    ours.map(|(_, value)| *value).collect()
}

fn meant([layout, variant]: [&str; 2]) -> [&str; 2] {
    match layout.is_empty() {
        true => [USUAL, ""],
        false => [layout, variant],
    }
}

fn pairs<'a>(read: &[(&str, &'a str)]) -> Vec<[&'a str; 2]> {
    let mut variants = lines(read, VARIANT);
    if variants.is_empty() {
        variants.push("");
    }
    let with = |layout: &'a str| {
        variants
            .iter()
            .map(move |variant| meant([layout, *variant]))
    };
    lines(read, LAYOUT).into_iter().flat_map(with).collect()
}

fn named([layout, variant]: [&str; 2]) -> String {
    format!("{layout} {variant}").trim_end().to_string()
}

fn each([layouts, variants]: [&str; 2]) -> Vec<[&str; 2]> {
    let mut variants = variants.split(',');
    let with = |layout| [layout, variants.next().unwrap_or_default()];
    layouts.split(',').map(with).collect()
}

fn settings_of(all: &[[&str; 2]]) -> String {
    let [layouts, variants] = [0, 1].map(|at| {
        let one: Vec<&str> = all.iter().map(|pair| pair[at]).collect();
        one.join(",")
    });
    let layouts = format!("{LAYOUT}=\"{layouts}\"");
    match all.iter().all(|[_, variant]| variant.is_empty()) {
        true => layouts,
        false => t(
            "%s and %s",
            &[&layouts, &format!("{VARIANT}=\"{variants}\"")],
        ),
    }
}

fn us_first(chosen: [&str; 2]) -> String {
    let mut all = each(chosen);
    let other = all.iter().skip(1).position(|[layout, _]| *layout == USUAL);
    let first = other.map_or([USUAL, ""], |at| all.remove(at + 1));
    all.insert(0, first);
    settings_of(&all)
}

pub fn on_splash(yours: &Yours) -> Result<bool, String> {
    let read = texts::splash(&yours.written);
    let wanted = meant([LAYOUT, VARIANT].map(|key| texts::value(&yours.settings, key)));
    let (taken, strange): (Vec<[&str; 2]>, Vec<[&str; 2]>) = pairs(&read)
        .into_iter()
        .partition(|pair| pair.iter().all(|value| plain(value)));
    if let Some(other) = taken.iter().find(|pair| **pair != wanted) {
        let words = "The boot splash would ask for the disk password on the keyboard layout %s, and everything else here uses %s. In /etc/default/keyboard, write XKBLAYOUT and XKBVARIANT once each, as in %s, with no space at the = and nothing before or after";
        let chosen = if yours.chosen() { wanted } else { *other };
        let example = match texts::other_letters(chosen[0]) {
            true => us_first(chosen),
            false => settings_of(&each(chosen)),
        };
        return Err(t(words, &[&named(*other), &named(wanted), &example]));
    }
    Ok(strange.is_empty() && !taken.is_empty())
}

pub fn saved(places: &Places, runs: &mut dyn Runs, yours: &Yours) {
    let name = format!("cached_UTF-8_{}.kmap.gz", backspace(&yours.settings));
    let place = places.keymaps().join(name);
    let wanted = match yours.chosen() {
        true => places.keymaps().is_dir(),
        false => place.exists(),
    };
    if yours.console && wanted {
        let place = place.to_string_lossy().into_owned();
        let command = Command {
            program: SAVES,
            args: vec!["--save-keyboard".to_string(), place],
            input: Input::Nothing,
        };
        let _ = runs.run(&command, &[]);
    }
}

fn chooses(yours: &Yours, on_splash: bool) -> bool {
    let read = texts::splash(&yours.written);
    let options = match on_splash {
        true => lines(&read, OPTIONS),
        false => vec![texts::value(&yours.settings, OPTIONS)],
    };
    let one = |line: &&str| {
        line.split(',')
            .any(|option| option.trim().starts_with(SWITCH))
    };
    !options.is_empty() && options.iter().all(one)
}

pub fn chosen(runs: &mut dyn Runs, yours: &Yours) -> Result<Keymap, String> {
    let made = runs.run(&make(&yours.settings), &[])?;
    let text = whole(&made, &texts::layouts(&yours.settings).join(","))?;
    Ok(Keymap::parse(&text))
}

pub fn typed(keymap: &Keymap, yours: &Yours, on_splash: bool) -> Result<Option<String>, String> {
    if keymap.types(LETTER) {
        return Ok(None);
    }
    let value = |key: &str| texts::value(&yours.settings, key);
    let layouts = Some(value(LAYOUT)).filter(|layouts| !layouts.is_empty());
    let all = [layouts.unwrap_or(USUAL), value(VARIANT)];
    let (starts, first) = (each(all)[0][0], us_first(all));
    let own = !value("KMAP").is_empty();
    match keymap.behind && chooses(yours, on_splash) {
        true if on_splash || own || keymap.switches => Ok(Some(t(SWITCHED, &[&starts, &first]))),
        true => Err(t(STUCK, &[&starts, &first])),
        false if all[1].contains(',') => Err(t(MUTE, &[&all[0], &first])),
        false => Err(t(MUTE, &[&named(all), &first])),
    }
}

pub fn on_console(places: &Places, runs: &mut dyn Runs) -> Result<bool, String> {
    let yours = yours(places)?;
    match chosen(runs, &yours) {
        Ok(keymap) => Ok(typed(&keymap, &yours, false).is_ok()),
        Err(why) if yours.chosen() => Err(why),
        Err(_) => Ok(true),
    }
}

pub fn load(text: &str) -> Result<(), String> {
    let limit = Limit::secs(LONGEST).english().feed(text);
    let output = limit.capture("loadkeys", &["--quiet", "-"]);
    let words = "This console keeps its old layout: %s";
    match output {
        Ok(output) if output.ok() => Ok(()),
        Ok(output) => Err(t(words, &[&output.errors().trim()])),
        Err(error) => Err(t(words, &[&error])),
    }
}

pub fn untypable(letter: char) -> String {
    let words = "Your keyboard's layout can't type %s where the disk password is asked for. Leave it out of the password, or pick another layout";
    t(words, &[&letter])
}

pub fn loaded(loader: &str) -> Option<String> {
    let line = loader
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix(LOADS))?;
    let place = line.split('\'').nth(1)?;
    place.starts_with(PLACE).then(|| place.to_string())
}

pub fn problems(
    listing: &str,
    splash: &Output,
    console: &Output,
    keyboard: &str,
    wanted: &Keymap,
) -> Vec<Problem> {
    let read = texts::splash(keyboard);
    let taken = lines(&read, LAYOUT).into_iter().filter(|line| plain(line));
    let names = taken.flat_map(|line| line.split(','));
    let names = names.filter_map(|name| name.split('(').next());
    let names: Vec<&str> = names.filter(|name| !name.is_empty()).collect();
    let mut found = bootimage::keyboard_problems(listing, &names);
    let same = splash.ok() && texts::splash(&splash.text()) == read;
    if bootimage::splashes(listing) && !same {
        found.push(Problem::Splash);
    }
    if !console.ok() || Keymap::parse(&console.text()) != *wanted {
        found.push(Problem::Console);
    }
    found
}

pub fn judged(
    listing: &str,
    keyboard: &str,
    wanted: &Keymap,
    file: &mut dyn FnMut(&str) -> Result<Output, String>,
) -> Result<Vec<Problem>, String> {
    let splash = file(SPLASH)?;
    let loader = file(LOADER)?;
    let console = match loaded(&loader.text()) {
        Some(place) => file(place.trim_start_matches('/'))?,
        None => Output::default(),
    };
    Ok(problems(listing, &splash, &console, keyboard, wanted))
}

fn asked(keyboard: &str) -> Vec<[&str; 2]> {
    let mut found = pairs(&texts::splash(keyboard));
    if found.is_empty() {
        found.push([USUAL, ""]);
    }
    found
}

pub fn left(
    runs: &mut dyn Runs,
    image: &Path,
    listing: &str,
    yours: &Yours,
) -> Result<(Option<Keymap>, Vec<Problem>), String> {
    let mut file = |name: &str| runs.run(&bootimage::file(image, name), &[]);
    let mut found = Vec::new();
    if bootimage::splashes(listing) && bootimage::holds(listing, SPLASH) {
        let splash = file(SPLASH)?;
        if !splash.ok() || asked(&splash.text()) != asked(&yours.written) {
            found.push(Problem::Splash);
        }
    }
    if !yours.console || !bootimage::holds(listing, LOADER.trim_start_matches("usr/")) {
        return Ok((None, found));
    }
    let loader = file(LOADER)?;
    let console = match loaded(&loader.text()) {
        Some(place) => file(place.trim_start_matches('/'))?,
        None => loader,
    };
    let (loads, usual) = (Keymap::parse(&console.text()), chosen(runs, yours).ok());
    let same = match &usual {
        Some(usual) => loads == *usual,
        None => loads.types(LETTER),
    };
    if !console.ok() || !same && loads != Keymap::default() {
        found.push(Problem::Console);
    }
    Ok((usual, found))
}
