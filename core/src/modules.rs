use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::bootimage::{module, plain};
use crate::kernels;
use crate::options::ALWAYS;
use crate::places::Places;
use crate::root;

const ALIASES: [&str; 3] = ["crypto-", "fs-", "md-"];

#[derive(Debug, Default)]
struct Table {
    needs: BTreeMap<String, Vec<String>>,
    aliases: BTreeMap<String, Vec<String>>,
}

impl Table {
    fn read(folder: &Path) -> Table {
        let text = |name: &str| kernels::text(&folder.join(name)).unwrap_or_default();
        let mut table = Table::default();
        for line in text("modules.dep").lines() {
            let (path, needs) = line.split_once(':').unwrap_or_default();
            if let Some(name) = module(path) {
                let needs = needs.split_whitespace().filter_map(module).collect();
                table.needs.insert(name, needs);
            }
        }
        for line in text("modules.softdep").lines() {
            let mut words = line.split_whitespace();
            if let (Some("softdep"), Some(name)) = (words.next(), words.next()) {
                let asks = words.filter(|word| !word.contains(':')).map(plain);
                table.needs.entry(plain(name)).or_default().extend(asks);
            }
        }
        for line in text("modules.alias").lines() {
            let mut words = line.split_whitespace().skip(1);
            let (Some(alias), Some(name)) = (words.next(), words.next()) else {
                continue;
            };
            if ALIASES.iter().any(|start| alias.starts_with(start)) {
                let names = table.aliases.entry(plain(alias)).or_default();
                names.push(plain(name));
            }
        }
        table
    }

    fn answers(&self, name: &str) -> Vec<String> {
        let known = self.aliases.get(name);
        let known = known.or_else(|| self.aliases.get(&format!("fs_{name}")));
        known.cloned().unwrap_or_else(|| vec![name.to_string()])
    }

    fn whole(&self, names: &BTreeSet<String>) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        let mut left: Vec<String> = names.iter().cloned().collect();
        while let Some(name) = left.pop() {
            for module in self.answers(&name) {
                if found.insert(module.clone()) {
                    let needs = self.needs.get(&module);
                    left.extend(needs.into_iter().flatten().cloned());
                }
            }
        }
        found
    }
}

fn ciphers(crypto: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for block in crypto.split("\n\n") {
        let field = |wanted: &str| {
            let mut fields = block.lines().filter_map(|line| line.split_once(':'));
            fields.find_map(|(key, value)| (key.trim() == wanted).then(|| value.trim()))
        };
        let holds = field("refcnt").and_then(|count| count.parse::<u32>().ok());
        if holds.is_none_or(|holds| holds < 2) {
            continue;
        }
        let provider = field("module").filter(|name| *name != "kernel");
        found.extend(provider.map(plain));
        let parts = field("name").unwrap_or_default().split(['(', ')', ',']);
        let parts = parts.map(|part| part.trim_start_matches('_'));
        let parts = parts.filter(|part| !part.is_empty());
        found.extend(parts.map(|part| plain(&format!("crypto-{part}"))));
    }
    found
}

pub fn needed(places: &Places) -> BTreeSet<String> {
    let mut names = root::modules(places);
    names.extend(ALWAYS.iter().map(|name| name.to_string()));
    let crypto = kernels::text(&places.ciphers()).unwrap_or_default();
    names.extend(ciphers(&crypto));
    let names: BTreeSet<String> = names.iter().map(|name| plain(name)).collect();
    let mut found = names.clone();
    for release in kernels::releases(&places.boot()) {
        let table = Table::read(&places.modules().join(release));
        found.extend(table.whole(&names));
    }
    found
}
