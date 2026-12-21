use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use solanum_common::words::t;

use crate::disk::ran;
use crate::kernels::{self, KEPT, Start};
use crate::luks::{Command, Input};
use crate::places::Places;
use crate::runs::Runs;

pub const UPDATE: &str = "update-grub";
const SETTINGS: u32 = 0o644;
const CHOICE: &str = "GRUB_DEFAULT='";
const ONCE: &str = "next_entry";
const NO_WRITES_ON: [&str; 2] = ["diskfilter", "lvm"];
const NO_WRITES_IN: [&str; 8] = [
    "btrfs", "cpiofs", "newc", "odc", "romfs", "squash4", "tarfs", "zfs",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Held {
    data: Vec<u8>,
    mode: u32,
}

pub type Fresh = (PathBuf, Option<Vec<u8>>);

#[derive(Debug)]
pub struct Before {
    files: Vec<(PathBuf, Option<Held>)>,
    menu: Option<Held>,
}

pub struct Grub<'a> {
    pub places: &'a Places,
    pub runs: &'a mut dyn Runs,
}

fn held(file: &Path) -> Result<Option<Held>, String> {
    let read = || {
        let mode = fs::metadata(file)?.mode();
        fs::read(file).map(|data| Held { data, mode })
    };
    match read() {
        Ok(held) => Ok(Some(held)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(t("Can't read %s: %s", &[&file.display(), &error])),
    }
}

fn put(file: &Path, held: Option<&Held>) -> io::Result<()> {
    if let Some(Held { data, mode }) = held {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        return solanum_common::fs::install(file, data, *mode);
    }
    fs::remove_file(file).or_else(|error| match error.kind() {
        io::ErrorKind::NotFound => Ok(()),
        _ => Err(error),
    })
}

pub fn by_another(file: &Path, program: &str) -> String {
    let words = "%s holds something %s didn't write. Move your own lines to another file in /etc/default/grub.d, such as zz-yours.cfg, and delete this one";
    t(words, &[&file.display(), &program])
}

fn chosen(id: &str) -> String {
    format!("{CHOICE}{id}'\n")
}

fn plain(id: &str) -> bool {
    let fits = |letter: char| letter.is_ascii_alphanumeric() || "._+>-".contains(letter);
    !id.is_empty() && id.chars().all(fits)
}

fn entry_line() -> Option<&'static Regex> {
    static LINE: OnceLock<Option<Regex>> = OnceLock::new();
    LINE.get_or_init(|| {
        Regex::new(r"^(\s*)menuentry '((?:[^']|'\\'')*)'.*\$menuentry_id_option '([^']*)'").ok()
    })
    .as_ref()
}

fn normal(id: &str) -> bool {
    id.starts_with("gnulinux-simple-") || id.starts_with("gnulinux-") && id.contains("-advanced-")
}

pub fn missing(places: &Places) -> Option<String> {
    (!places.grub_menu().exists()).then(|| {
        t(
            "GRUB doesn't start this computer: there's no /boot/grub/grub.cfg",
            &[],
        )
    })
}

pub fn timeout(menu: &str) -> Option<(String, i64)> {
    let mut found = None;
    let mut lines = menu.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if let Some(style) = line.strip_prefix("set timeout_style=") {
            let seconds = lines.next()?.strip_prefix("set timeout=")?.parse().ok()?;
            found = Some((style.to_string(), seconds));
        }
    }
    found
}

pub fn options(menu: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    let mut ours = false;
    for line in menu.lines() {
        if let Some(entry) = entry_line().and_then(|shape| shape.captures(line)) {
            ours = normal(&entry[3]);
        }
        let mut words = line.split_whitespace();
        if ours && words.next() == Some("linux") {
            found.push(words.skip(1).map(str::to_string).collect());
        }
    }
    found
}

pub fn others(menu: &str) -> Vec<String> {
    let title = |line: &str| {
        let entry = entry_line()?.captures(line)?;
        let other = entry[1].is_empty() && entry[3].starts_with("osprober-");
        other.then(|| entry[2].replace("'\\''", "'"))
    };
    menu.lines().filter_map(title).collect()
}

impl Grub<'_> {
    pub fn menu(&self) -> String {
        kernels::text(&self.places.grub_menu()).unwrap_or_default()
    }

    fn ran(&mut self, program: &'static str, args: &[&str]) -> Result<String, String> {
        let command = Command {
            program,
            args: args.iter().map(|arg| arg.to_string()).collect(),
            input: Input::Nothing,
        };
        ran(self.runs, &command, &[]).map(|output| output.text())
    }

    pub fn update(&mut self) -> Result<(), String> {
        self.runs.without_apt()?;
        self.ran(UPDATE, &[]).map(drop)
    }

    fn writable(&mut self) -> Result<bool, String> {
        let folder = self.places.boot().join("grub");
        let folder = folder.to_string_lossy();
        let on = self.ran("grub-probe", &["--target=abstraction", &folder])?;
        let within = self.ran("grub-probe", &["--target=fs", &folder])?;
        let within = within.trim();
        let apart = on
            .split_whitespace()
            .any(|each| NO_WRITES_ON.contains(&each));
        Ok(!apart && !within.is_empty() && !NO_WRITES_IN.contains(&within))
    }

    pub fn entry(&mut self, release: &str) -> Result<String, String> {
        if let Some(why) = missing(self.places) {
            return Err(why);
        }
        let found = match kernels::entry(&self.menu(), release) {
            Some(id) => id,
            None => {
                self.update()?;
                kernels::entry(&self.menu(), release)
                    .ok_or_else(|| t("GRUB's menu has no entry for %s", &[&release]))?
            }
        };
        match plain(&found) {
            true => Ok(found),
            false => Err(t(
                "GRUB's entry for %s isn't one this can write: %s",
                &[&release, &found],
            )),
        }
    }

    fn begun(&mut self, fresh: &[Fresh]) -> Result<Before, String> {
        self.runs.without_apt()?;
        let files = fresh
            .iter()
            .map(|(file, _)| Ok((file.clone(), held(file)?)));
        Ok(Before {
            files: files.collect::<Result<_, String>>()?,
            menu: held(&self.places.grub_menu())?,
        })
    }

    fn tried(
        &mut self,
        fresh: &[Fresh],
        before: &Before,
        right: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        for ((file, data), (_, old)) in fresh.iter().zip(&before.files) {
            let held = data.as_ref().map(|data| Held {
                data: data.clone(),
                mode: old.as_ref().map_or(SETTINGS, |old| old.mode),
            });
            put(file, held.as_ref())
                .map_err(|error| t("Can't write %s: %s", &[&file.display(), &error]))?;
        }
        self.update()?;
        right(&self.menu())
    }

    pub fn put_back(&mut self, before: &Before) -> Result<(), String> {
        let failed = "Putting %s back failed too: %s, so GRUB's settings may still hold the change";
        let mut left = Vec::new();
        for (file, old) in &before.files {
            if let Err(error) = put(file, old.as_ref()) {
                left.push(t(failed, &[&file.display(), &error]));
            }
        }
        if !left.is_empty() {
            return Err(left.join(". "));
        }
        let Err(why) = self.update() else {
            return Ok(());
        };
        let place = self.places.grub_menu();
        if held(&place)? == before.menu {
            return Ok(());
        }
        put(&place, before.menu.as_ref()).map_err(|error| {
            let again = "GRUB's settings are back as they were, but %s. %s couldn't be put back either: %s, so it may still hold the change";
            t(again, &[&why, &place.display(), &error])
        })
    }

    pub fn written(
        &mut self,
        fresh: &[Fresh],
        right: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<Before, String> {
        let before = self.begun(fresh)?;
        let Err(why) = self.tried(fresh, &before, right) else {
            return Ok(before);
        };
        Err(match self.put_back(&before) {
            Ok(()) => why,
            Err(left) => format!("{why}. {left}"),
        })
    }

    pub fn changed(
        &mut self,
        name: &str,
        text: Option<&str>,
        right: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        let file = self.places.more_grub_settings().join(name);
        let fresh = (file, text.map(|text| text.into()));
        self.written(&[fresh], right).map(drop)
    }

    fn ours(&self) -> Result<(), String> {
        let file = self.places.more_grub_settings().join(KEPT);
        let Some(Held { data, .. }) = held(&file)? else {
            return Ok(());
        };
        let text = String::from_utf8_lossy(&data);
        let id = text.trim_start_matches(CHOICE).trim_end_matches("'\n");
        match plain(id) && chosen(id) == text {
            true => Ok(()),
            false => Err(by_another(&file, "solanum-kernel")),
        }
    }

    pub fn start(&mut self, id: &str) -> Result<(), String> {
        self.ours()?;
        let line = chosen(id);
        self.changed(KEPT, Some(&line), |menu| {
            let later = "GRUB still starts another kernel: a file in /etc/default/grub.d after %s chooses it";
            match kernels::menu_default(menu).as_deref() == Some(id) {
                true => Ok(()),
                false => Err(t(later, &[&KEPT])),
            }
        })
    }

    pub fn newest(&mut self) -> Result<(), String> {
        self.ours()?;
        self.changed(KEPT, None, |menu| {
            let other = "GRUB still starts another kernel: GRUB_DEFAULT in /etc/default/grub or a file in /etc/default/grub.d chooses it";
            let found = kernels::menu_default(menu);
            match found.is_some_and(|entry| kernels::start(&entry) == Start::Newest) {
                true => Ok(()),
                false => Err(t(other, &[])),
            }
        })
    }

    pub fn once(&mut self, release: &str) -> Result<(), String> {
        if !self.writable()? {
            let by_hand = "GRUB can't write to this /boot, so it would start %s every time, not once. Choose it yourself: restart, press Esc right after the computer's logo, open Advanced options and pick %s";
            return Err(t(by_hand, &[&release, &release]));
        }
        self.runs.without_apt()?;
        let id = self.entry(release)?;
        let place = self.places.grub_environment();
        let before = held(&place)?;
        let done = self.ran("grub-reboot", &[&id]).and_then(|_| {
            match kernels::environment(self.places).get(ONCE) == Some(&id) {
                true => Ok(()),
                false => Err(t("%s didn't take the choice", &[&place.display()])),
            }
        });
        let Err(why) = done else {
            return Ok(());
        };
        let failed =
            "%s. Putting %s back failed too: %s, so the next start may be another kernel's";
        put(&place, before.as_ref())
            .map_err(|error| t(failed, &[&why, &place.display(), &error]))?;
        Err(why)
    }
}
