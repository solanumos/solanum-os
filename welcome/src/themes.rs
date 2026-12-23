use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use solanum_common::paths;
use solanum_common::run::Limit;
use solanum_common::theme::Theme;
use solanum_common::words::t;

use crate::art::Inks;
use crate::tools::THEME;

const READS: u64 = 10;
const SETS: u64 = 180;
const FOLDER: &str = "themes";
const FILE: &str = "theme.toml";
const FIRST: [&str; 8] = [
    "solanum-dark",
    "solanum-light",
    "catppuccin",
    "catppuccin-latte",
    "nord",
    "rose-pine",
    "reef",
    "flexoki-light",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub name: String,
    pub label: String,
    pub inks: Inks,
}

fn folders() -> [PathBuf; 2] {
    [paths::yours(FOLDER), paths::package(FOLDER)]
}

fn label(name: &str) -> String {
    let word = |word: &str| {
        let mut letters = word.chars();
        let first = letters.next().map(char::to_uppercase);
        first
            .into_iter()
            .flatten()
            .chain(letters)
            .collect::<String>()
    };
    name.split('-').map(word).collect::<Vec<_>>().join(" ")
}

fn whole(file: &Theme) -> Theme {
    let mut theme = Theme::default();
    for key in file.keys() {
        if let Some(value) = file.value(key) {
            let _ = theme.set(key, value);
        }
    }
    theme
}

fn find(name: &str) -> Option<Look> {
    let plain = !name.is_empty() && !name.contains(['/', '.']);
    let files = folders().map(|folder| folder.join(name).join(FILE));
    let file = files.iter().find(|file| plain && file.is_file())?;
    let theme = whole(&Theme::load(file).ok()?);
    Some(Look {
        name: name.to_string(),
        label: label(name),
        inks: Inks::of(&theme),
    })
}

pub fn first() -> Vec<Look> {
    FIRST.into_iter().filter_map(find).collect()
}

pub fn labelled(label: &str) -> Option<Look> {
    find(&label.trim().to_lowercase().replace(' ', "-"))
}

pub fn count() -> usize {
    let folders = folders()
        .into_iter()
        .filter_map(|folder| fs::read_dir(folder).ok());
    let entries = folders.flatten().flatten();
    let themes = entries.filter(|entry| entry.path().join(FILE).is_file());
    themes
        .map(|entry| entry.file_name())
        .collect::<BTreeSet<_>>()
        .len()
}

pub fn current() -> String {
    let output = Limit::secs(READS).capture(THEME, &["current"]);
    let output = output.ok().filter(|output| output.ok());
    output.map_or_else(String::new, |output| output.text().trim().to_string())
}

pub fn set(name: &str) -> Result<(), String> {
    let output = Limit::secs(SETS)
        .capture(THEME, &["set", name])
        .map_err(|error| t("%s didn't start: %s", &[&THEME, &error]))?;
    if output.ok() {
        return Ok(());
    }
    let errors = output.errors();
    let said = errors.lines().rfind(|line| !line.trim().is_empty());
    Err(said.map_or_else(|| t("The theme didn't change", &[]), str::to_string))
}
