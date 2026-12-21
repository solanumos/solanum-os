use std::collections::BTreeMap;

use solanum_common::run::Output;
use solanum_common::words::t;

use crate::bootimage::{self, Problem};
use crate::commands;
use crate::hands::Hands;
use crate::texts;

pub const LOADER: &str = "usr/bin/setupcon";
pub const SPLASH: &str = "etc/default/keyboard";
const LOADS: &str = "loadkeys ";
const PLACE: &str = "/etc/console-setup/";
const ALTGR: &str = "AltGr";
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

pub fn of(hands: &mut dyn Hands, id: &str) -> Result<Keymap, String> {
    let failed = |why: &str| {
        let words = "The keyboard layout %s can't be made ready for the start: %s";
        t(words, &[&id, &why])
    };
    let command = commands::make_keymap(&texts::keyboard(id));
    let made = hands.run(&command, None, &mut |_| {})?;
    if !made.ok() {
        let errors = made.errors();
        return Err(failed(errors.trim().lines().last().unwrap_or_default()));
    }
    match Keymap::parse(&made.text()) {
        map if map == Keymap::default() => Err(failed(&t("its keymap is empty", &[]))),
        map => Ok(map),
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
    if !splash.ok() || splash.text().trim() != keyboard.trim() {
        found.push(Problem::Splash);
    }
    if !console.ok() || Keymap::parse(&console.text()) != *wanted {
        found.push(Problem::Console);
    }
    found
}
