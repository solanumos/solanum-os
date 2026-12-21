use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use solanum_common::run::Output;
use solanum_common::words::t;

use crate::luks::{Command, Input};

pub const TPM_OPTION: &str = "tpm2-device=auto";
pub const CRYPT: &str = "dm_crypt";
const PREFIX: &str = "initrd.img-";
const BESIDE: &str = ".new";
const CRYPTTAB: &str = "etc/crypttab";
const CMDLINE: &str = "dracut cmdline:";
const WAITS_FOR: &str = "rd.luks.uuid=";
const INIT: &str = "init";
const LINE: &str = r"^[-bcdlps][-rwxsStT]{9}\s+\d+\s+\S+\s+\S+\s+\d+(?:,\s*\d+)?\s+[A-Z][a-z]{2}\s+\d+\s+(?:\d{4}|\d+:\d{2})\s+(.+)$";
const LOCK: [&str; 4] = [
    "bin/systemd-cryptsetup",
    "bin/systemd-tty-ask-password-agent",
    "lib/systemd/system-generators/systemd-cryptsetup-generator",
    "libcryptsetup.so.12",
];
const CONSOLE: [&str; 5] = [
    "bin/setupcon",
    "bin/loadkeys",
    "bin/kbd_mode",
    "lib/udev/console-setup",
    "10-console.rules",
];
const SPLASH: &str = "sbin/plymouthd";
const LAYOUT_RULES: &str = "share/X11/xkb/rules/evdev";
const LAYOUTS: &str = "share/X11/xkb/symbols";
const TPM: [&str; 5] = [
    "libcryptsetup-token-systemd-tpm2.so",
    "libtss2-esys.so.0",
    "libtss2-mu.so.0",
    "libtss2-rc.so.0",
    "libtss2-tcti-device.so.0",
];

pub type Look = fn(&Path) -> Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    pub mapper: String,
    pub uuid: String,
    pub tpm: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Needs {
    pub release: String,
    pub modules: Vec<String>,
    pub lock: Option<Lock>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    pub whole: bool,
    pub listing: String,
    pub crypttab: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Cut,
    Kernel(String),
    Module(String),
    Piece(&'static str),
    NoLine(String),
    OtherDisk(String),
    NoWait(String),
    NoTpm(String),
    Layout(String),
    Splash,
    Console,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rebuild {
    pub image: PathBuf,
    pub fresh: PathBuf,
    pub make: Command,
    pub list: Command,
    pub crypttab: Command,
}

pub fn path(boot: &Path, release: &str) -> PathBuf {
    boot.join(format!("{PREFIX}{release}"))
}

fn looks(image: &Path) -> (Command, Command) {
    let image = image.to_string_lossy().into_owned();
    let command = |args: Vec<String>| Command {
        program: "lsinitrd",
        args,
        input: Input::Nothing,
    };
    let file = vec!["-f".to_string(), CRYPTTAB.to_string(), image.clone()];
    (command(vec![image]), command(file))
}

pub fn list(image: &Path) -> Command {
    looks(image).0
}

pub fn crypttab(image: &Path) -> Command {
    looks(image).1
}

pub fn file(image: &Path, name: &str) -> Command {
    let image = image.to_string_lossy().into_owned();
    Command {
        program: "lsinitrd",
        args: vec!["-f".to_string(), name.to_string(), image],
        input: Input::Nothing,
    }
}

pub fn rebuild(boot: &Path, release: &str) -> Rebuild {
    let image = path(boot, release);
    let fresh = boot.join(format!("{PREFIX}{release}{BESIDE}"));
    let args = vec![
        "--force".to_string(),
        fresh.to_string_lossy().into_owned(),
        release.to_string(),
    ];
    let (list, crypttab) = looks(&fresh);
    Rebuild {
        image,
        fresh,
        make: Command {
            program: "dracut",
            args,
            input: Input::Nothing,
        },
        list,
        crypttab,
    }
}

pub fn drivers(device: &Path) -> Vec<String> {
    let Ok(place) = fs::canonicalize(device) else {
        return Vec::new();
    };
    let driver = |folder: &Path| {
        let module = fs::read_link(folder.join("driver/module")).ok()?;
        Some(module.file_name()?.to_str()?.to_string())
    };
    let found: BTreeSet<String> = place.ancestors().filter_map(driver).collect();
    found.into_iter().collect()
}

fn plain(name: &str) -> String {
    name.replace('-', "_")
}

fn module(path: &str) -> Option<String> {
    let (name, end) = path.rsplit('/').next()?.split_once(".ko")?;
    (end.is_empty() || end.starts_with('.')).then(|| plain(name))
}

pub fn loadable(modules_dep: &str, names: &[String]) -> Vec<String> {
    let there: BTreeSet<String> = modules_dep
        .lines()
        .filter_map(|line| module(line.split_once(':')?.0))
        .collect();
    names
        .iter()
        .filter(|name| there.contains(&plain(name)))
        .cloned()
        .collect()
}

pub fn wanted(
    modules: &Path,
    release: &str,
    names: &[&str],
    disk: &Path,
) -> Result<Vec<String>, String> {
    let place = modules.join(release).join("modules.dep");
    let dep = fs::read_to_string(&place)
        .map_err(|error| t("Can't read %s: %s", &[&place.display(), &error]))?;
    let mut all = drivers(disk);
    all.extend(names.iter().map(|name| name.to_string()));
    Ok(loadable(&dep, &all))
}

fn paths(listing: &str) -> BTreeSet<String> {
    static SHAPE: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(shape) = SHAPE.get_or_init(|| Regex::new(LINE).ok()) else {
        return BTreeSet::new();
    };
    let path = |line: &str| {
        let found = shape.captures(line)?;
        let path = found[1].split(" -> ").next()?.to_string();
        Some(path.strip_prefix("usr/").unwrap_or(&path).to_string())
    };
    listing.lines().filter_map(path).collect()
}

fn there(paths: &BTreeSet<String>, piece: &str) -> bool {
    match piece.contains('/') {
        true => paths.contains(piece),
        false => paths
            .iter()
            .any(|path| path.rsplit('/').next() == Some(piece)),
    }
}

fn waits_for(listing: &str, uuid: &str) -> bool {
    let cmdline = listing.rsplit_once(CMDLINE).map_or("", |(_, rest)| rest);
    cmdline
        .split_whitespace()
        .filter_map(|word| word.strip_prefix(WAITS_FOR))
        .map(|found| found.strip_prefix("luks-").unwrap_or(found))
        .any(|found| found.eq_ignore_ascii_case(uuid))
}

fn other_disk(device: &str, uuid: &str) -> bool {
    let named = ["/dev/disk/by-uuid/", "UUID="]
        .iter()
        .find_map(|start| device.strip_prefix(start));
    named.is_some_and(|found| !found.trim_matches('"').eq_ignore_ascii_case(uuid))
}

fn lock_problems(image: &Image, paths: &BTreeSet<String>, lock: &Lock) -> Vec<Problem> {
    let mut problems = Vec::new();
    let lines = image.crypttab.lines().map(str::split_whitespace);
    let line = lines
        .map(Iterator::collect::<Vec<&str>>)
        .find(|fields| fields.len() > 1 && fields[0] == lock.mapper);
    match line {
        None => problems.push(Problem::NoLine(lock.mapper.clone())),
        Some(fields) => {
            if other_disk(fields[1], &lock.uuid) {
                problems.push(Problem::OtherDisk(lock.mapper.clone()));
            }
            let options = fields.get(3).copied().unwrap_or_default();
            if lock.tpm && !options.split(',').any(|option| option == TPM_OPTION) {
                problems.push(Problem::NoTpm(lock.mapper.clone()));
            }
        }
    }
    if !waits_for(&image.listing, &lock.uuid) {
        problems.push(Problem::NoWait(lock.uuid.clone()));
    }
    let tpm = TPM.iter().filter(|_| lock.tpm);
    let pieces = LOCK.iter().chain(tpm);
    problems.extend(
        pieces
            .filter(|piece| !there(paths, piece))
            .map(|piece| Problem::Piece(piece)),
    );
    problems
}

pub fn keyboard_problems(listing: &str, layouts: &[&str]) -> Vec<Problem> {
    let paths = paths(listing);
    let missing = |piece: &&&str| !there(&paths, piece);
    let console = CONSOLE.iter().filter(missing);
    let mut problems: Vec<Problem> = console.map(|piece| Problem::Piece(piece)).collect();
    if there(&paths, SPLASH) {
        if !there(&paths, LAYOUT_RULES) {
            problems.push(Problem::Piece(LAYOUT_RULES));
        }
        let gone = |layout: &&&str| !paths.contains(&format!("{LAYOUTS}/{layout}"));
        let gone = layouts.iter().filter(gone);
        problems.extend(gone.map(|layout| Problem::Layout(layout.to_string())));
    }
    problems
}

impl Image {
    pub fn read(listed: &Output, crypttab: &Output) -> Image {
        Image {
            whole: listed.ok() && crypttab.ok(),
            listing: listed.text(),
            crypttab: crypttab.text(),
        }
    }

    pub fn problems(&self, needs: &Needs) -> Vec<Problem> {
        if !self.whole {
            return vec![Problem::Cut];
        }
        let paths = paths(&self.listing);
        let folder = format!("lib/modules/{}/", needs.release);
        let modules: BTreeSet<String> = paths
            .iter()
            .filter(|path| path.starts_with(&folder))
            .filter_map(|path| module(path))
            .collect();
        let mut problems = Vec::new();
        if !there(&paths, "lib/systemd/systemd") || !paths.contains(INIT) {
            problems.push(Problem::Piece(INIT));
        }
        if modules.is_empty() {
            problems.push(Problem::Kernel(needs.release.clone()));
        } else {
            let missing = needs
                .modules
                .iter()
                .filter(|name| !modules.contains(&plain(name)));
            problems.extend(missing.cloned().map(Problem::Module));
        }
        if let Some(lock) = &needs.lock {
            problems.extend(lock_problems(self, &paths, lock));
        }
        problems
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let words = match self {
            Problem::Cut => t("an end: it can't be read through", &[]),
            Problem::Kernel(release) => t("the modules of the kernel %s", &[release]),
            Problem::Module(name) => t("the module %s", &[name]),
            Problem::Piece(path) => path.rsplit('/').next().unwrap_or(path).to_string(),
            Problem::NoLine(mapper) => t("a crypttab line for %s", &[mapper]),
            Problem::OtherDisk(mapper) => t("this disk in the crypttab line for %s", &[mapper]),
            Problem::NoWait(uuid) => format!("{WAITS_FOR}luks-{uuid}"),
            Problem::NoTpm(mapper) => t("%s for %s", &[&TPM_OPTION, mapper]),
            Problem::Layout(id) => t("the boot splash's keyboard layout %s", &[id]),
            Problem::Splash => t("your keyboard's layout for the boot splash", &[]),
            Problem::Console => t("your keyboard's layout for the console", &[]),
        };
        formatter.write_str(&words)
    }
}

pub fn lacks(release: &str, problems: &[Problem]) -> String {
    let all: Vec<String> = problems.iter().map(Problem::to_string).collect();
    t(
        "The boot image for %s lacks %s",
        &[&release, &all.join(", ")],
    )
}
