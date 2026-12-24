use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use solanum_common::run::Output;
use solanum_common::words::t;

use crate::kernels;
use crate::luks::{Command, Input};
use crate::places::Places;
use crate::root::{self, BY_UUID};

pub const TPM_OPTION: &str = "tpm2-device=auto";
pub const CRYPT: &str = "dm_crypt";
const PREFIX: &str = "initrd.img-";
const KERNEL: &str = "vmlinuz-";
const BESIDE: &str = ".new";
const CRYPTTAB: &str = "etc/crypttab";
const CMDLINE: &str = "dracut cmdline:";
const WAITS_FOR: &str = "rd.luks.uuid=";
const VIRTUAL: &str = "devices/virtual";
const INIT: &str = "init";
const SYSTEMD: &str = "lib/systemd/systemd";
const HOPS: usize = 8;
const LINE: &str = r"^[-bcdlps][-rwxsStT]{9}\s+\d+\s+\S+\s+\S+\s+\d+(?:,\s*\d+)?\s+[A-Z][a-z]{2}\s+\d+\s+(?:\d{4}|\d+:\d{2})\s+(.+)$";
pub const LOCK: [&str; 4] = [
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
    NotByUuid(String),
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

pub fn unfinished(boot: &Path) -> Vec<PathBuf> {
    let left = |name: String| {
        let release = name.strip_prefix(PREFIX)?.strip_suffix(BESIDE)?;
        let whole = boot.join(format!("{KERNEL}{release}{BESIDE}")).exists();
        (!whole).then(|| boot.join(&name))
    };
    let entries = fs::read_dir(boot).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| left(entry.file_name().into_string().ok()?))
        .collect()
}

fn standing_for(place: &Path) -> Vec<PathBuf> {
    let virtual_one = |folder: &&Path| {
        let above = folder.ancestors().nth(2);
        above.is_some_and(|above| above.ends_with(VIRTUAL))
    };
    let links = place.ancestors().find(virtual_one).map(fs::read_dir);
    let links = links.into_iter().flatten().flatten().flatten();
    links
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_symlink()))
        .filter(|entry| entry.file_name() != "subsystem")
        .filter_map(|entry| fs::canonicalize(entry.path()).ok())
        .collect()
}

pub fn drivers(device: &Path) -> Vec<String> {
    let Ok(place) = fs::canonicalize(device) else {
        return Vec::new();
    };
    let driver = |folder: &Path| {
        let module = fs::read_link(folder.join("driver/module")).ok()?;
        Some(module.file_name()?.to_str()?.to_string())
    };
    let others = standing_for(&place);
    let places = std::iter::once(&place).chain(&others);
    let found: BTreeSet<String> = places
        .flat_map(|place| place.ancestors().filter_map(driver))
        .collect();
    found.into_iter().collect()
}

pub fn plain(name: &str) -> String {
    name.replace('-', "_")
}

pub fn module(path: &str) -> Option<String> {
    let (name, end) = path.rsplit('/').next()?.split_once(".ko")?;
    (end.is_empty() || end.starts_with('.')).then(|| plain(name))
}

fn listed(table: &str) -> BTreeSet<String> {
    let paths = table.lines().filter_map(|line| line.split(':').next());
    paths.filter_map(module).collect()
}

pub fn kernel_has(places: &Places, release: &str, names: &[String]) -> Result<(), String> {
    let folder = places.modules().join(release);
    let read = |path: &Path| kernels::text(path).unwrap_or_default();
    let Some(builtin) = kernels::text(&folder.join("modules.builtin")) else {
        return Ok(());
    };
    let loadable = listed(&read(&folder.join("modules.dep")));
    let builtin = listed(&builtin);
    let running = read(&places.loaded());
    let mut running = running.lines().filter_map(|line| line.split(' ').next());
    let gone = running.find(|name| {
        let wanted = names.iter().any(|each| plain(each) == *name);
        wanted && !loadable.contains(*name) && !builtin.contains(*name)
    });
    let words = "The kernel %s has no module %s, and this computer can't start without it";
    gone.map_or(Ok(()), |name| Err(t(words, &[&release, &name])))
}

pub fn loadable(modules_dep: &str, names: &[String]) -> Vec<String> {
    let there = listed(modules_dep);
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

fn resolved(link: &str, target: &str) -> String {
    let mut parts: Vec<&str> = link.split('/').collect();
    parts.pop();
    if target.starts_with('/') {
        parts.clear();
    }
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let whole = parts.join("/");
    whole.strip_prefix("usr/").unwrap_or(&whole).to_string()
}

fn links(listing: &str) -> BTreeMap<String, String> {
    let link = |line: &str| {
        let (_, target) = line.rsplit_once(" -> ")?;
        let path = paths(line).pop_first()?;
        let to = resolved(&path, target);
        Some((path, to))
    };
    listing.lines().filter_map(link).collect()
}

fn lands(paths: &BTreeSet<String>, links: &BTreeMap<String, String>, path: &str) -> bool {
    let mut at = path;
    for _ in 0..HOPS {
        match links.get(at) {
            Some(next) => at = next,
            None => return paths.contains(at),
        }
    }
    false
}

fn named(path: &str, piece: &str) -> bool {
    match piece.contains('/') {
        true => path == piece,
        false => path.rsplit('/').next() == Some(piece),
    }
}

fn there(paths: &BTreeSet<String>, links: &BTreeMap<String, String>, piece: &str) -> bool {
    let mut found = paths.iter().filter(|path| named(path, piece));
    found.any(|path| lands(paths, links, path))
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
    let named = BY_UUID.iter().find_map(|start| device.strip_prefix(start));
    named.is_some_and(|found| !found.trim_matches('"').eq_ignore_ascii_case(uuid))
}

fn opens(line: &str, mapper: &str, uuid: &str) -> bool {
    let fields: Vec<&str> = line.split_whitespace().collect();
    let [name, device, ..] = fields.as_slice() else {
        return false;
    };
    let named = BY_UUID.iter().find_map(|start| device.strip_prefix(start));
    let ours = named.map_or(*name == mapper, |_| !other_disk(device, uuid));
    ours && !name.starts_with('#')
}

fn lock_problems(image: &Image, lock: &Lock) -> Vec<Problem> {
    let mut problems = Vec::new();
    match root::line(&image.crypttab, &lock.mapper) {
        None => problems.push(Problem::NoLine(lock.mapper.clone())),
        Some(fields) => {
            if other_disk(fields[1], &lock.uuid) {
                problems.push(Problem::OtherDisk(lock.mapper.clone()));
            } else if lock.tpm && !root::by_uuid(&fields, &lock.uuid) {
                problems.push(Problem::NotByUuid(lock.mapper.clone()));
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
    problems.extend(image.without(&LOCK));
    if lock.tpm {
        problems.extend(image.without(&TPM));
    }
    problems
}

pub fn holds(listing: &str, piece: &str) -> bool {
    there(&paths(listing), &links(listing), piece)
}

pub fn splashes(listing: &str) -> bool {
    holds(listing, SPLASH)
}

pub fn only_console(problem: &Problem) -> bool {
    match problem {
        Problem::Console => true,
        Problem::Piece(piece) => CONSOLE.contains(piece),
        _ => false,
    }
}

pub fn keyboard_problems(listing: &str, layouts: &[&str]) -> Vec<Problem> {
    let (paths, links) = (paths(listing), links(listing));
    let missing = |piece: &&&str| !there(&paths, &links, piece);
    let console = CONSOLE.iter().filter(missing);
    let mut problems: Vec<Problem> = console.map(|piece| Problem::Piece(piece)).collect();
    if there(&paths, &links, SPLASH) {
        if !there(&paths, &links, LAYOUT_RULES) {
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

    pub fn without(&self, pieces: &[&'static str]) -> Vec<Problem> {
        let (paths, links) = (paths(&self.listing), links(&self.listing));
        let missing = pieces.iter().filter(|piece| !there(&paths, &links, piece));
        missing.map(|piece| Problem::Piece(piece)).collect()
    }

    pub fn shut(&self, locks: &[(String, String)]) -> Vec<Problem> {
        let shut = |(mapper, uuid): &&(String, String)| {
            let mut lines = self.crypttab.lines();
            !lines.any(|line| opens(line, mapper, uuid)) && !waits_for(&self.listing, uuid)
        };
        let missing = locks.iter().filter(shut);
        missing
            .map(|(mapper, _)| Problem::NoLine(mapper.clone()))
            .collect()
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
        let links = links(&self.listing);
        if !there(&paths, &links, SYSTEMD) || !lands(&paths, &links, INIT) {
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
            problems.extend(lock_problems(self, lock));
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
            Problem::NotByUuid(mapper) => {
                t("the disk's UUID in the crypttab line for %s", &[mapper])
            }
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
