use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use solanum_common::words::t;
use solanum_common::{fs as files, log, paths};

const FOLDER: &str = "/usr/share/solanum/reset.d";
const OWN: &str = ".config/solanum";
const MOST: u64 = 64 * 1024;
const NEVER: [&str; 26] = [
    "Desktop",
    "Documents",
    "Downloads",
    "Music",
    "Pictures",
    "Public",
    "Templates",
    "Videos",
    ".ssh",
    ".gnupg",
    ".pki",
    ".aws",
    ".kube",
    ".password-store",
    ".netrc",
    ".git-credentials",
    ".mozilla",
    ".librewolf",
    ".thunderbird",
    ".config/mozilla",
    ".config/chromium",
    ".config/google-chrome",
    ".config/BraveSoftware",
    ".config/net.imput.helium",
    ".local/share/keyrings",
    ".local/share/solanum",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    moves: Vec<String>,
    stays: Vec<String>,
}

pub fn named(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.split('-').all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

fn plain(path: &str) -> bool {
    !path.contains(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

pub fn within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn never(path: &str) -> bool {
    NEVER
        .iter()
        .any(|kept| within(path, kept) || within(kept, path))
}

fn own(name: &str) -> String {
    format!("{OWN}/{name}")
}

impl Tool {
    fn new(name: &str) -> Tool {
        Tool {
            name: name.to_string(),
            moves: vec![own(name)],
            stays: Vec::new(),
        }
    }

    fn read(name: &str, text: &str) -> Tool {
        let mut tool = Tool::new(name);
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            let (path, into) = match line.strip_prefix('!') {
                Some(path) => (path, &mut tool.stays),
                None => (line, &mut tool.moves),
            };
            if !plain(path) || (!line.starts_with('!') && never(path)) {
                log::warn(format_args!(
                    "{FOLDER}/{name} names {path:?}, which Reset never touches, so it's left out"
                ));
            } else if !into.iter().any(|known| known == path) {
                into.push(path.to_string());
            }
        }
        tool
    }

    pub fn label(&self) -> String {
        let words = self.name.replace('-', " ");
        let mut letters = words.chars();
        let first = letters.next().map(|letter| letter.to_ascii_uppercase());
        t(&first.into_iter().chain(letters).collect::<String>(), &[])
    }

    pub fn yours(&self) -> Vec<String> {
        let home = paths::home();
        let found = self
            .moves
            .iter()
            .flat_map(|path| found(&home, path, &self.stays))
            .collect();
        apart(found)
    }
}

fn found(home: &Path, path: &str, stays: &[String]) -> Vec<String> {
    let Ok(info) = home.join(path).symlink_metadata() else {
        return Vec::new();
    };
    if stays.iter().any(|kept| within(path, kept)) {
        return Vec::new();
    }
    if !info.is_dir() || !stays.iter().any(|kept| within(kept, path)) {
        return vec![path.to_string()];
    }
    let mut names: Vec<String> = Vec::new();
    for entry in fs::read_dir(home.join(path))
        .into_iter()
        .flatten()
        .flatten()
    {
        match entry.file_name().into_string() {
            Ok(name) => names.push(name),
            Err(name) => log::warn(format_args!("{path}/{name:?} stays: its name isn't UTF-8")),
        }
    }
    names.sort();
    names
        .iter()
        .flat_map(|name| found(home, &format!("{path}/{name}"), stays))
        .collect()
}

pub fn apart(mut all: Vec<String>) -> Vec<String> {
    all.sort();
    all.dedup();
    let inside = |path: &String| all.iter().any(|other| other != path && within(path, other));
    let kept: Vec<String> = all.iter().filter(|path| !inside(path)).cloned().collect();
    kept
}

fn shipped(name: &str) -> bool {
    [
        paths::package(name),
        paths::templates(name),
        paths::reload_d().join(name),
    ]
    .iter()
    .any(|path| path.exists())
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| named(name))
        .collect();
    names.sort();
    names
}

pub fn tools() -> Vec<Tool> {
    let mut tools: BTreeMap<String, Tool> = BTreeMap::new();
    for name in names(Path::new(FOLDER)) {
        match files::read_text(&Path::new(FOLDER).join(&name), MOST) {
            Ok(text) => {
                tools.insert(name.clone(), Tool::read(&name, &text));
            }
            Err(error) => log::warn(format_args!("{FOLDER}/{name} can't be read: {error}")),
        }
    }
    for name in names(&paths::home().join(OWN)) {
        let claimed = tools
            .values()
            .any(|tool| tool.moves.iter().any(|path| within(&own(&name), path)));
        if !claimed && shipped(&name) {
            tools.insert(name.clone(), Tool::new(&name));
        }
    }
    tools.into_values().collect()
}
