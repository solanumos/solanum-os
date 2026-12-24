use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use regex::Regex;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::bootimage;
use crate::places::Places;
use crate::root;

pub const BOOT: &str = "/boot";
pub const RELEASE: &str = "[0-9][0-9A-Za-z.+_-]{0,63}";
pub const KEPT: &str = "solanum-kernel.cfg";
const RUNNING: &str = "/proc/sys/kernel/osrelease";
const PREFIX: &str = "vmlinuz-";
const IMAGE: &str = "linux-image-";
const SETTING: &str = "GRUB_DEFAULT=";
const DRIVER: &str = "nvidia.ko";
const GARBAGE: [&str; 4] = [".rpmsave", ".rpmnew", ".sig", ".old"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kernel {
    pub release: String,
    pub package: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    Newest,
    Kernel(String),
    Entry(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lack {
    Image,
    Driver,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kernels {
    pub kernels: Vec<Kernel>,
    pub first: Option<String>,
    pub lack: Lack,
    pub running: Option<String>,
    pub starts: Start,
    pub once: Option<Start>,
}

impl Kernel {
    pub fn builder(&self) -> Option<String> {
        let package = self.package.as_ref()?;
        let whole = status(package).is_ok_and(|state| state.chars().nth(1) == Some('i'));
        Some(match whole {
            true => format!("sudo dpkg-reconfigure {package}"),
            false => "sudo dpkg --configure -a".to_string(),
        })
    }

    pub fn newer_than_its_image(&self, places: &Places) -> bool {
        let itself = changed(&image(&places.boot(), &self.release));
        let made = changed(&bootimage::path(&places.boot(), &self.release));
        self.package.is_none() && itself.zip(made).is_some_and(|(itself, made)| itself > made)
    }
}

fn chunks(text: &str) -> Vec<(bool, &str)> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut digits = text.starts_with(|letter: char| letter.is_ascii_digit());
    for (at, letter) in text.char_indices() {
        if letter.is_ascii_digit() != digits {
            chunks.push((digits, &text[start..at]));
            (start, digits) = (at, letter.is_ascii_digit());
        }
    }
    if start < text.len() {
        chunks.push((digits, &text[start..]));
    }
    chunks
}

pub fn order(first: &str, second: &str) -> Ordering {
    let (left, right) = (chunks(first), chunks(second));
    for (one, other) in left.iter().zip(&right) {
        let found = match (one, other) {
            ((true, one), (true, other)) => {
                let (one, other) = (one.trim_start_matches('0'), other.trim_start_matches('0'));
                one.len().cmp(&other.len()).then_with(|| one.cmp(other))
            }
            ((_, one), (_, other)) => one.cmp(other),
        };
        if found != Ordering::Equal {
            return found;
        }
    }
    left.len().cmp(&right.len())
}

fn garbage(name: &str) -> bool {
    name.contains(".dpkg-") || GARBAGE.iter().any(|end| name.ends_with(end))
}

pub fn releases(boot: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(boot) else {
        return Vec::new();
    };
    let mut found: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| !garbage(name) && boot.join(name).is_file())
        .filter_map(|name| name.strip_prefix(PREFIX).map(str::to_string))
        .filter(|release| !release.is_empty())
        .collect();
    found.sort_by(|first, second| order(first, second));
    found
}

fn image(boot: &Path, release: &str) -> PathBuf {
    boot.join(format!("{PREFIX}{release}"))
}

fn nameable(letter: u8) -> bool {
    letter.is_ascii_lowercase() || letter.is_ascii_digit() || b"+-.".contains(&letter)
}

fn owners(boot: &Path, releases: &[String]) -> Result<HashMap<String, String>, String> {
    let mut found = HashMap::new();
    if releases.is_empty() {
        return Ok(found);
    }
    let paths: Vec<String> = releases
        .iter()
        .map(|each| image(boot, each).to_string_lossy().into_owned())
        .collect();
    let mut args = vec!["-S"];
    args.extend(paths.iter().map(String::as_str));
    for line in query(&args)?.lines() {
        let Some((name, path)) = line.split_once(": ") else {
            continue;
        };
        let release = Path::new(path)
            .file_name()
            .and_then(|file| file.to_str())
            .and_then(|file| file.strip_prefix(PREFIX));
        if let Some(release) = release.filter(|_| !name.contains([' ', ','])) {
            found.insert(release.to_string(), name.to_string());
        }
    }
    let loose: Vec<(&String, String)> = releases
        .iter()
        .filter(|release| !found.contains_key(*release) && release.bytes().all(nameable))
        .map(|release| (release, format!("{IMAGE}{release}")))
        .collect();
    let there = versions(&loose.iter().map(|(_, name)| name).collect::<Vec<_>>())?;
    let held = loose
        .into_iter()
        .filter(|(_, name)| there.contains_key(name));
    found.extend(held.map(|(release, name)| (release.clone(), name)));
    Ok(found)
}

fn versions(packages: &[&String]) -> Result<HashMap<String, String>, String> {
    let mut found = HashMap::new();
    if packages.is_empty() {
        return Ok(found);
    }
    let mut args = vec![
        "-W",
        "-f",
        "${Package}\\t${db:Status-Abbrev}\\t${Version}\\n",
    ];
    args.extend(packages.iter().map(|name| name.as_str()));
    for line in query(&args)?.lines() {
        let mut fields = line.split('\t');
        let (Some(name), Some(status), Some(version)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if !matches!(status.chars().nth(1), Some('n' | 'c')) && !version.is_empty() {
            found.insert(name.to_string(), version.to_string());
        }
    }
    Ok(found)
}

pub fn package(places: &Places, release: &str) -> Result<Option<String>, String> {
    Ok(owners(&places.boot(), &[release.to_string()])?.remove(release))
}

fn query(args: &[&str]) -> Result<String, String> {
    let output = Limit::secs(30)
        .english()
        .capture("dpkg-query", args)
        .map_err(|error| t("Can't start dpkg-query: %s", &[&error]))?;
    if output.timed_out || output.cut_short || !matches!(output.code, Some(0 | 1)) {
        let errors = output.errors();
        let last = errors.lines().rev().find(|line| !line.trim().is_empty());
        return Err(t(
            "dpkg-query failed: %s",
            &[&last.unwrap_or_default().trim()],
        ));
    }
    Ok(output.text())
}

pub fn status(package: &str) -> Result<String, String> {
    let text = query(&["-W", "-f", "${db:Status-Abbrev}", package])?;
    Ok(text.trim_end().to_string())
}

pub fn startable(places: &Places, release: &str, package: Option<&str>) -> Result<(), String> {
    if !bootimage::path(&places.boot(), release).is_file() {
        return Err(t(
            "%s has no boot image in /boot, so it can't start",
            &[&release],
        ));
    }
    if refused(places, release) {
        return Err(t(
            "%s has no boot image made for it, so it may not start",
            &[&release],
        ));
    }
    if !places.modules().join(release).join("modules.dep").is_file() {
        return Err(t(
            "%s has no modules in /lib/modules, so it can't start",
            &[&release],
        ));
    }
    let Some(package) = package else {
        return Ok(());
    };
    match status(package)? {
        found if found.starts_with("ii") => Ok(()),
        _ => Err(t(
            "%s isn't fully installed, so it may not start",
            &[&package],
        )),
    }
}

pub fn installed_package(name: &str) -> Result<bool, String> {
    let name = name.to_string();
    Ok(versions(&[&name])?.contains_key(&name))
}

pub fn installed(boot: &Path) -> Result<Vec<Kernel>, String> {
    let releases = releases(boot);
    let owners = owners(boot, &releases)?;
    let packages: Vec<&String> = owners.values().collect();
    let versions = versions(&packages)?;
    Ok(releases
        .into_iter()
        .map(|release| {
            let package = owners.get(&release).cloned();
            let version = package
                .as_ref()
                .and_then(|name| versions.get(name).cloned());
            Kernel {
                release,
                package,
                version,
            }
        })
        .collect())
}

pub fn text(path: &Path) -> Option<String> {
    let data = fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&data).into_owned())
}

pub fn running() -> Option<String> {
    let text = fs::read_to_string(RUNNING).ok()?;
    Some(text.trim().to_string()).filter(|release| !release.is_empty())
}

fn unquoted(value: &str) -> &str {
    for quote in ['\'', '"'] {
        if let Some(rest) = value.strip_prefix(quote) {
            return rest.split(quote).next().unwrap_or_default();
        }
    }
    value.split_whitespace().next().unwrap_or_default()
}

fn chosen_in(text: &str) -> Option<String> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix(SETTING))
        .map(|value| unquoted(value.trim()).to_string())
        .last()
}

fn setting_files(places: &Places) -> Vec<PathBuf> {
    let mut files = vec![places.grub_settings()];
    let mut more: Vec<PathBuf> = fs::read_dir(places.more_grub_settings())
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    more.retain(|path| path.extension().is_some_and(|end| end == "cfg"));
    more.sort();
    files.extend(more);
    files
}

pub fn setting(places: &Places) -> String {
    setting_files(places)
        .iter()
        .filter_map(|file| chosen_in(&text(file)?))
        .last()
        .unwrap_or_default()
}

pub fn way_back(places: &Places) -> String {
    let files = setting_files(places);
    let chooses = |file: &&PathBuf| text(file).as_deref().and_then(chosen_in).is_some();
    match files.iter().rev().find(chooses) {
        Some(file) if file.ends_with(KEPT) => {
            t("solanum-kernel newest starts the newest again", &[])
        }
        _ if setting(places) == "saved" => t(
            "sudo grub-set-default 0 starts the first in GRUB's menu again",
            &[],
        ),
        Some(file) => t(
            "Take the GRUB_DEFAULT line out of %s, then run sudo update-grub",
            &[&file.display()],
        ),
        None => t("sudo update-grub makes GRUB's menu again", &[]),
    }
}

pub fn environment(places: &Places) -> HashMap<String, String> {
    let text = text(&places.grub_environment()).unwrap_or_default();
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn entry_release(entry: &str) -> Option<String> {
    static ENTRY: OnceLock<Option<Regex>> = OnceLock::new();
    let pattern = ENTRY
        .get_or_init(|| Regex::new(r"^gnulinux-(.+)-(?:advanced|recovery)-[^>]+$").ok())
        .as_ref()?;
    let last = entry.rsplit('>').next().unwrap_or(entry);
    let found = pattern.captures(last)?;
    Some(found[1].to_string())
}

fn menu_line() -> Option<&'static Regex> {
    static LINE: OnceLock<Option<Regex>> = OnceLock::new();
    LINE.get_or_init(|| {
        Regex::new(r"^\s*(menuentry|submenu) .*\$menuentry_id_option '([^']*)'").ok()
    })
    .as_ref()
}

pub fn entry(menu: &str, release: &str) -> Option<String> {
    let pattern = menu_line()?;
    let mut submenu = String::new();
    for line in menu.lines() {
        let Some(found) = pattern.captures(line) else {
            continue;
        };
        let id = &found[2];
        if &found[1] == "submenu" && id.starts_with("gnulinux-advanced-") {
            submenu = id.to_string();
        } else if &found[1] == "menuentry"
            && id.contains("-advanced-")
            && entry_release(id).as_deref() == Some(release)
        {
            return Some(match submenu.is_empty() {
                true => id.to_string(),
                false => format!("{submenu}>{id}"),
            });
        }
    }
    None
}

pub fn menu_default(menu: &str) -> Option<String> {
    menu.lines()
        .filter_map(|line| line.trim().strip_prefix("set default=\""))
        .filter_map(|rest| rest.strip_suffix('"'))
        .find(|value| !value.contains('$'))
        .map(str::to_string)
}

pub fn start(entry: &str) -> Start {
    let last = entry.rsplit('>').next().unwrap_or(entry);
    if entry.is_empty() || entry == "0" || last.starts_with("gnulinux-simple-") {
        return Start::Newest;
    }
    match entry_release(entry) {
        Some(release) => Start::Kernel(release),
        None => Start::Entry(entry.to_string()),
    }
}

fn unfinished(release: &str) -> bool {
    let state = status(&format!("{IMAGE}{release}")).unwrap_or_default();
    matches!(state.chars().nth(1), Some('U' | 'F' | 'H'))
}

fn changed(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|info| info.modified()).ok()
}

fn refused(places: &Places, release: &str) -> bool {
    let image = changed(&bootimage::path(&places.boot(), release));
    let refusal = changed(&places.refused(release));
    refusal.is_some_and(|refusal| image.is_none_or(|image| refusal > image))
}

fn passed_over(places: &Places, release: &str) -> bool {
    let image = changed(&bootimage::path(&places.boot(), release));
    let menu = changed(&places.grub_menu());
    let since = image.zip(menu).is_some_and(|(image, menu)| image > menu);
    refused(places, release) || since && places.refused(release).exists()
}

pub fn driver(places: &Places) -> Option<String> {
    let entries = fs::read_dir(places.driver_source()).ok()?;
    let entries = entries.flatten().map(|entry| entry.path());
    let versions = entries
        .filter(|path| !path.is_symlink() && path.join("source").exists())
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()));
    versions.max_by(|one, other| order(one, other))
}

pub fn driven(places: &Places, release: &str) -> bool {
    let entries = fs::read_dir(places.built_modules(release));
    let names = entries.into_iter().flatten().flatten();
    names
        .map(|entry| entry.file_name())
        .any(|name| name.to_string_lossy().starts_with(DRIVER))
}

pub fn failed(places: &Places, version: &str, release: &str) -> bool {
    let notes = text(&places.driver_notes().join("failed")).unwrap_or_default();
    let words = |line: &str| {
        let mut words = line.split(' ');
        (words.next(), words.next()) == (Some(version), Some(release))
    };
    notes.lines().any(words)
}

fn first(places: &Places, kernels: &[Kernel]) -> Option<String> {
    let image = |release: &str| bootimage::path(&places.boot(), release).metadata();
    let fits = |release: &str| image(release).is_ok_and(|info| info.len() > 0);
    let newest = kernels.last()?.release.clone();
    let releases = kernels.iter().rev().map(|kernel| kernel.release.as_str());
    let whole: Vec<&str> = releases
        .filter(|release| fits(release) && !passed_over(places, release))
        .collect();
    let version = driver(places).unwrap_or_default();
    let drives = |release: &str| driven(places, release) && !failed(places, &version, release);
    let driver = whole.iter().find(|release| drives(release));
    let other = driver.or(whole.first()).filter(|whole| **whole != newest);
    let passed = || {
        driver.is_some() && !drives(&newest)
            || root::opens_a_disk(places)
            || unfinished(&newest)
            || passed_over(places, &newest)
    };
    Some(match other {
        Some(other) if passed() => other.to_string(),
        _ => newest,
    })
}

fn lack(places: &Places, kernels: &[Kernel], first: Option<&str>) -> Lack {
    let newest = kernels.last().map(|kernel| kernel.release.as_str());
    let made = |release| {
        bootimage::path(&places.boot(), release).is_file() && !passed_over(places, release)
    };
    let without = |release| made(release) && !driven(places, release);
    match newest.is_some_and(without) && first.is_some_and(|first| driven(places, first)) {
        true => Lack::Driver,
        false => Lack::Image,
    }
}

pub fn read(places: &Places) -> Result<Kernels, String> {
    let kernels = installed(&places.boot())?;
    let environment = environment(places);
    let saved = |key: &str| environment.get(key).cloned().unwrap_or_default();
    let mut chosen = setting(places);
    if chosen == "saved" {
        chosen = saved("saved_entry");
    }
    let once = Some(saved("next_entry")).filter(|entry| !entry.is_empty());
    let first = first(places, &kernels);
    Ok(Kernels {
        lack: lack(places, &kernels, first.as_deref()),
        first,
        kernels,
        running: running(),
        starts: start(&chosen),
        once: once.as_deref().map(start),
    })
}

impl Kernels {
    pub fn newest(&self) -> Option<&str> {
        self.kernels.last().map(|kernel| kernel.release.as_str())
    }

    pub fn named(&self, start: &Start) -> Option<String> {
        match start {
            Start::Newest => self.first.clone(),
            Start::Kernel(release) | Start::Entry(release) => Some(release.clone()),
        }
    }

    pub fn starting(&self) -> Option<String> {
        let chosen = self.named(&self.starts).filter(|release| self.has(release));
        chosen.or_else(|| self.first.clone())
    }

    pub fn has(&self, release: &str) -> bool {
        self.kernels.iter().any(|kernel| kernel.release == release)
    }
}
