use std::fs;
use std::io;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use solanum_common::words::t;

use crate::disk::said;
use crate::kernels::{self, KEPT, Start};
use crate::luks::{Command, Input};
use crate::places::Places;
use crate::runs::Runs;

pub const UPDATE: &str = "update-grub";
const SETTINGS: u32 = 0o644;
const MENU: u32 = 0o600;

pub struct Grub<'a> {
    pub places: &'a Places,
    pub runs: &'a mut dyn Runs,
}

fn held(file: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(file) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(t("Can't read %s: %s", &[&file.display(), &error])),
    }
}

fn put(file: &Path, data: Option<&[u8]>, mode: u32) -> io::Result<()> {
    if let Some(data) = data {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        return solanum_common::fs::install(file, data, mode);
    }
    fs::remove_file(file).or_else(|error| match error.kind() {
        io::ErrorKind::NotFound => Ok(()),
        _ => Err(error),
    })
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

    pub fn update(&mut self) -> Result<(), String> {
        let command = Command {
            program: UPDATE,
            args: Vec::new(),
            input: Input::Nothing,
        };
        let output = self.runs.run(&command, &[])?;
        match output.ok() {
            true => Ok(()),
            false => Err(t("%s failed: %s", &[&UPDATE, &said(&output)])),
        }
    }

    pub fn entry(&mut self, release: &str) -> Result<String, String> {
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

    fn tried(
        &mut self,
        file: &Path,
        text: Option<&str>,
        right: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        put(file, text.map(str::as_bytes), SETTINGS)
            .map_err(|error| t("Can't write %s: %s", &[&file.display(), &error]))?;
        self.update()?;
        right(&self.menu())
    }

    fn put_back(
        &mut self,
        file: &Path,
        before: Option<&[u8]>,
        menu: Option<&[u8]>,
    ) -> Result<(), String> {
        let failed = "Putting %s back failed too: %s, so GRUB's settings may still hold the change";
        put(file, before, SETTINGS).map_err(|error| t(failed, &[&file.display(), &error]))?;
        let Err(why) = self.update() else {
            return Ok(());
        };
        let place = self.places.grub_menu();
        if held(&place)?.as_deref() == menu {
            return Ok(());
        }
        put(&place, menu, MENU).map_err(|error| {
            let again = "%s is back as it was, but %s. %s couldn't be put back either: %s, so it may still hold the change";
            t(again, &[&file.display(), &why, &place.display(), &error])
        })
    }

    pub fn changed(
        &mut self,
        name: &str,
        text: Option<&str>,
        right: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<(), String> {
        let file = self.places.more_grub_settings().join(name);
        let before = held(&file)?;
        let menu = held(&self.places.grub_menu())?;
        let Err(why) = self.tried(&file, text, right) else {
            return Ok(());
        };
        match self.put_back(&file, before.as_deref(), menu.as_deref()) {
            Ok(()) => Err(why),
            Err(left) => Err(format!("{why}. {left}")),
        }
    }

    pub fn start(&mut self, id: &str) -> Result<(), String> {
        let line = format!("GRUB_DEFAULT='{id}'\n");
        self.changed(KEPT, Some(&line), |menu| {
            let later = "GRUB still starts another kernel: a file in /etc/default/grub.d after %s chooses it";
            match kernels::menu_default(menu).as_deref() == Some(id) {
                true => Ok(()),
                false => Err(t(later, &[&KEPT])),
            }
        })
    }

    pub fn newest(&mut self) -> Result<(), String> {
        self.changed(KEPT, None, |menu| {
            let other = "GRUB still starts another kernel: GRUB_DEFAULT in /etc/default/grub or a file in /etc/default/grub.d chooses it";
            let found = kernels::menu_default(menu);
            match found.is_some_and(|entry| kernels::start(&entry) == Start::Newest) {
                true => Ok(()),
                false => Err(t(other, &[])),
            }
        })
    }
}
