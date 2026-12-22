use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;

use solanum_common::run::{Limit, Output};
use solanum_common::words::t;

use crate::bootimage::{self, Problem};
use crate::commands;
use crate::hands::Hands;
use crate::luks::{Command, Input};
use crate::places::Places;
use crate::runs::Runs;
use crate::texts;

pub const LOADER: &str = "usr/bin/setupcon";
pub const SPLASH: &str = "etc/default/keyboard";
const LOADS: &str = "loadkeys ";
const PLACE: &str = "/etc/console-setup/";
const ALTGR: &str = "AltGr";
const LONGEST: u64 = 20;
const LEVELS: usize = 4;
const WITHOUT_ALTGR: usize = 2;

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

pub fn make(keyboard: &str) -> Command {
    let given = |key: &str, otherwise: &str| match texts::value(keyboard, key) {
        "" => otherwise.to_string(),
        value => value.to_string(),
    };
    let backspace = match texts::value(keyboard, "BACKSPACE") {
        "bs" => "bs",
        _ => "del",
    };
    let args = vec![
        "-backspace".to_string(),
        backspace.to_string(),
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

pub fn yours(places: &Places) -> Result<Option<String>, String> {
    let place = places.keyboard();
    match fs::read_to_string(&place) {
        Ok(text) if texts::layouts(&text).is_empty() => Ok(None),
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(t("Can't read %s: %s", &[&place.display(), &error])),
    }
}

pub fn typed(runs: &mut dyn Runs, keyboard: &str) -> Result<Keymap, String> {
    let made = runs.run(&make(keyboard), &[])?;
    whole(&made, &texts::layouts(keyboard).join(",")).map(|text| Keymap::parse(&text))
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
    let mut found = bootimage::keyboard_problems(listing, &texts::layouts(keyboard));
    let same = splash.ok() && splash.text().trim() == keyboard.trim();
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
