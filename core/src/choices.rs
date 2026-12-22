use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::keyboards;

pub const LANGUAGES: &str = "/usr/share/i18n/SUPPORTED";
pub const ENGLISH: &str = "en_US.UTF-8";
pub const UTC: &str = "UTC";
const SOURCES: &str = "/usr/share/i18n/locales";
const ZONES: &str = "/usr/share/zoneinfo";
const LETTERS: &str = "UTF-8";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
}

impl Choice {
    fn new(id: &str, label: &str) -> Choice {
        Choice {
            id: id.to_string(),
            label: label.to_string(),
        }
    }

    pub fn found(&self, typed: &str) -> bool {
        let text = format!("{} {}", self.label, self.id).to_lowercase();
        let typed = typed.to_lowercase();
        typed.split_whitespace().all(|word| text.contains(word))
    }
}

pub fn label(all: &[Choice], id: &str) -> String {
    let known = all.iter().find(|choice| choice.id == id);
    known.map_or_else(|| id.to_string(), |choice| choice.label.clone())
}

pub fn locales(supported: &str) -> BTreeSet<String> {
    let utf8 = |line: &str| {
        let (name, letters) = line.trim().split_once(' ')?;
        let plain = name.strip_suffix(".UTF-8").unwrap_or(name);
        let fits = letters.trim() == LETTERS && !plain.contains(['@', '.']);
        fits.then(|| format!("{plain}.{LETTERS}"))
    };
    supported.lines().filter_map(utf8).collect()
}

pub fn spoken(source: &str) -> Option<String> {
    let value = |key: &str| {
        let line = source.lines().find(|line| line.starts_with(key))?;
        let value = line[key.len()..].trim().trim_matches('"');
        (!value.is_empty()).then(|| value.to_string())
    };
    Some(format!("{}, {}", value("language")?, value("territory")?))
}

pub fn languages() -> Vec<Choice> {
    let supported = fs::read_to_string(LANGUAGES).unwrap_or_default();
    let named = |id: String| {
        let name = id.strip_suffix(".UTF-8").unwrap_or(&id);
        let source = fs::read_to_string(Path::new(SOURCES).join(name)).unwrap_or_default();
        Choice::new(&id, &spoken(&source).unwrap_or_else(|| name.to_string()))
    };
    let mut all: Vec<Choice> = locales(&supported).into_iter().map(named).collect();
    if all.is_empty() {
        all.push(Choice::new(ENGLISH, "English, United States"));
    }
    all.sort_by(|one, other| one.label.cmp(&other.label));
    all
}

pub fn layouts() -> Vec<Choice> {
    let all = keyboards::layouts().into_iter();
    all.map(|layout| Choice::new(&layout.id, &layout.label))
        .collect()
}

fn rows(table: &str) -> impl Iterator<Item = Vec<&str>> {
    let lines = table.lines().filter(|line| !line.starts_with('#'));
    lines.map(|line| line.split('\t').collect())
}

pub fn places(zones: &str, countries: &str) -> Vec<Choice> {
    let countries: BTreeMap<&str, &str> = rows(countries)
        .filter_map(|row| Some((*row.first()?, *row.get(1)?)))
        .collect();
    let place = |row: Vec<&str>| {
        let id = *row.get(2)?;
        let city = id.rsplit('/').next()?.replace('_', " ");
        let country = countries.get(row[0]).copied().unwrap_or(row[0]);
        Some(Choice::new(id, &format!("{city}, {country}")))
    };
    let mut all: Vec<Choice> = rows(zones).filter_map(place).collect();
    all.sort_by(|one, other| one.label.cmp(&other.label));
    all.insert(0, Choice::new(UTC, UTC));
    all
}

pub fn zones() -> Vec<Choice> {
    let read = |name: &str| fs::read_to_string(Path::new(ZONES).join(name)).unwrap_or_default();
    places(&read("zone.tab"), &read("iso3166.tab"))
}
