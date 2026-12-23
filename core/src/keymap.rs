use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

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
const LEVELS: usize = 4;
const LETTER: char = 'e';
const USUAL: &str = "us";
const SWITCH: &str = "grp:";
const MUTE: &str = "Your keyboard's layout, %s, can't type English letters, so nobody could type the disk password at the start. Put us before it in /etc/default/keyboard, as in XKBLAYOUT=\"us,%s\"";
const SWITCHED: &str = "Your keyboard starts on the layout %s, which can't type English letters: at the start, switch to another before you type the disk password. Or put us first in /etc/default/keyboard, as in XKBLAYOUT=\"us,%s\"";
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keymap {
    keys: BTreeMap<(u16, usize), String>,
}

fn level(names: &str) -> Option<usize> {
    names.split_whitespace().try_fold(0, |level, name| {
        Some(
            level
                | ["plain", "shift", "altgr"]
                    .iter()
                    .position(|one| *one == name)?,
        )
    })
}

fn letter(symbol: &str) -> Option<char> {
    let code = symbol.trim_start_matches('+').strip_prefix("U+")?;
    char::from_u32(u32::from_str_radix(code, 16).ok()?)
}

impl Keymap {
    pub fn parse(text: &str) -> Keymap {
        let mut keys = BTreeMap::new();
        for line in text.lines() {
            let Some((key, symbols)) = line.split_once('=') else {
                continue;
            };
            let Some((names, code)) = key.split_once("keycode ") else {
                continue;
            };
            let (Ok(code), Some(first)) = (code.trim().parse(), level(names)) else {
                continue;
            };
            let count = match names.trim().is_empty() {
                true => LEVELS,
                false => 1,
            };
            for (at, symbol) in symbols.split_whitespace().take(count).enumerate() {
                keys.insert((code, first + at), symbol.to_string());
            }
        }
        Keymap { keys }
    }

    pub fn types(&self, wanted: char) -> bool {
        let altgr = self.keys.values().any(|symbol| symbol == ALTGR);
        self.keys.iter().any(|((_, level), symbol)| {
            (altgr || *level < WITHOUT_ALTGR) && letter(symbol) == Some(wanted)
        })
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
        true => Ok(String::new()),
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

pub fn on_splash(yours: &Yours) -> Result<bool, String> {
    let read = texts::splash(&yours.written);
    let wanted = meant([LAYOUT, VARIANT].map(|key| texts::value(&yours.settings, key)));
    let (taken, strange): (Vec<[&str; 2]>, Vec<[&str; 2]>) = pairs(&read)
        .into_iter()
        .partition(|pair| pair.iter().all(|value| plain(value)));
    if let Some(other) = taken.iter().find(|pair| **pair != wanted) {
        let words = "The boot splash would ask for the disk password on the keyboard layout %s, and everything else here uses %s. In /etc/default/keyboard, write XKBLAYOUT and XKBVARIANT once each, as in XKBLAYOUT=\"%s\", with no space at the = and nothing before or after";
        let layout = if yours.chosen() { wanted[0] } else { other[0] };
        let example = texts::typable(layout).join(",");
        return Err(t(words, &[&named(*other), &named(wanted), &example]));
    }
    Ok(strange.is_empty() && !taken.is_empty())
}

pub fn saved(places: &Places, runs: &mut dyn Runs, yours: &Yours) {
    if yours.console && places.keymaps().is_dir() {
        let name = format!("cached_UTF-8_{}.kmap.gz", backspace(&yours.settings));
        let place = places.keymaps().join(name).to_string_lossy().into_owned();
        let command = Command {
            program: SAVES,
            args: vec!["--save-keyboard".to_string(), place],
            input: Input::Nothing,
        };
        let _ = runs.run(&command, &[]);
    }
}

fn switches(yours: &Yours, on_splash: bool) -> bool {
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

pub fn typed(
    runs: &mut dyn Runs,
    yours: &Yours,
    on_splash: bool,
) -> Result<(Keymap, Option<String>), String> {
    let layouts = texts::layouts(&yours.settings);
    let made = runs.run(&make(&yours.settings), &[])?;
    let text = whole(&made, &layouts.join(","))?;
    let keymap = Keymap::parse(&text);
    if keymap.types(LETTER) {
        return Ok((keymap, None));
    }
    let others: Vec<&str> = layouts.iter().copied().filter(|id| *id != USUAL).collect();
    let others = match others.is_empty() {
        true => USUAL.to_string(),
        false => others.join(","),
    };
    let behind = text
        .split_whitespace()
        .any(|symbol| letter(symbol) == Some(LETTER));
    match behind && switches(yours, on_splash) {
        true => Ok((keymap, Some(t(SWITCHED, &[&layouts[0], &others])))),
        false => Err(t(MUTE, &[&layouts.join(","), &others])),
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
