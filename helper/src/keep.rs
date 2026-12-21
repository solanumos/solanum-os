use std::error::Error;
use std::fs;
use std::io;
use std::path::Path;

use os_core::kernels::{self, KEPT, MENU};
use os_core::places::Places;
use solanum_common::events::{self, Event, Kind};
use solanum_common::lock;
use solanum_common::log;
use solanum_common::privilege::Call;
use solanum_common::run::Limit;
use solanum_common::words::t;

type Done = Result<(), Box<dyn Error>>;

pub const UPDATE_GRUB: &str = "update-grub";
pub const GRUB_TIME: u64 = 600;
const MARKED: &str = "/var/lib/solanum/os/kernels-marked";

pub fn ran(program: &str, args: &[&str], seconds: u64) -> Done {
    let output = Limit::secs(seconds)
        .english()
        .capture(program, args)
        .map_err(|error| t("Can't start %s: %s", &[&program, &error]))?;
    if output.ok() {
        return Ok(());
    }
    let errors = output.errors();
    let last = errors.lines().rev().find(|line| !line.trim().is_empty());
    Err(t(
        "%s failed: %s",
        &[&program, &last.unwrap_or_default().trim()],
    )
    .into())
}

pub fn menu() -> String {
    kernels::text(Path::new(MENU)).unwrap_or_default()
}

fn plain(id: &str) -> bool {
    let fits = |letter: char| letter.is_ascii_alphanumeric() || "._+>-".contains(letter);
    !id.is_empty() && id.chars().all(fits)
}

fn entry(release: &str) -> Result<String, Box<dyn Error>> {
    let found = match kernels::entry(&menu(), release) {
        Some(id) => id,
        None => {
            ran(UPDATE_GRUB, &[], GRUB_TIME)?;
            kernels::entry(&menu(), release)
                .ok_or_else(|| t("GRUB's menu has no entry for %s", &[&release]))?
        }
    };
    match plain(&found) {
        true => Ok(found),
        false => Err(t(
            "GRUB's entry for %s isn't one this can write: %s",
            &[&release, &found],
        )
        .into()),
    }
}

fn starts(id: &str) -> Done {
    if kernels::menu_default(&menu()).as_deref() == Some(id) {
        return Ok(());
    }
    let later =
        "GRUB still starts another kernel: a file in /etc/default/grub.d after %s chooses it";
    Err(t(later, &[&KEPT]).into())
}

pub fn put_back(before: Option<Vec<u8>>) -> Result<(), String> {
    let restored = match before {
        Some(data) => solanum_common::fs::install(Path::new(KEPT), &data, 0o644),
        None => fs::remove_file(KEPT).or_else(|error| match error.kind() {
            io::ErrorKind::NotFound => Ok(()),
            _ => Err(error),
        }),
    };
    if let Err(error) = restored {
        let failed = "Putting %s back failed too: %s, so GRUB's settings may still hold the change";
        return Err(t(failed, &[&KEPT, &error]));
    }
    ran(UPDATE_GRUB, &[], GRUB_TIME).map_err(|error| {
        let again = "%s is back as it was, but %s, so grub.cfg may still hold the change";
        t(again, &[&KEPT, &error])
    })
}

pub fn told(why: Box<dyn Error>, left: Result<(), String>) -> Box<dyn Error> {
    match left {
        Ok(()) => why,
        Err(left) => format!("{why}. {left}").into(),
    }
}

pub fn kept_now() -> Result<Option<Vec<u8>>, Box<dyn Error>> {
    match fs::read(KEPT) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(t("Can't read %s: %s", &[&KEPT, &error]).into()),
    }
}

pub fn marked() -> Result<Vec<String>, Box<dyn Error>> {
    let text = match fs::read_to_string(MARKED) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(t("Can't read %s: %s", &[&MARKED, &error]).into()),
    };
    Ok(text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.trim().to_string())
        .collect())
}

fn write_marked(names: &[String]) -> io::Result<()> {
    if names.is_empty() {
        return fs::remove_file(MARKED).or_else(|error| match error.kind() {
            io::ErrorKind::NotFound => Ok(()),
            _ => Err(error),
        });
    }
    if let Some(folder) = Path::new(MARKED).parent() {
        fs::create_dir_all(folder)?;
    }
    let text = format!("{}\n", names.join("\n"));
    solanum_common::fs::install(Path::new(MARKED), text.as_bytes(), 0o644)
}

fn auto(package: &str) -> Result<bool, Box<dyn Error>> {
    let output = Limit::secs(120)
        .english()
        .capture("apt-mark", &["showauto", "--", package])
        .map_err(|error| t("Can't start %s: %s", &[&"apt-mark", &error]))?;
    if !output.ok() {
        return Err(t("apt-mark failed: %s", &[&output.errors().trim()]).into());
    }
    Ok(output.text().lines().any(|line| line.trim() == package))
}

fn mark_manual(package: Option<String>) -> Result<Option<String>, Box<dyn Error>> {
    let Some(package) = package else {
        return Ok(None);
    };
    if !auto(&package)? {
        return Ok(None);
    }
    let mut names = marked()?;
    ran("apt-mark", &["manual", "--", &package], 120)?;
    if !names.contains(&package) {
        names.push(package.clone());
    }
    if let Err(error) = write_marked(&names) {
        if let Err(undone) = ran("apt-mark", &["auto", "--", &package], 120) {
            log::error(format_args!("{package} stays manual: {undone}"));
        }
        return Err(t("Can't write %s: %s", &[&MARKED, &error]).into());
    }
    Ok(Some(package))
}

pub fn unmark(packages: &[String]) -> Done {
    for package in packages {
        if kernels::installed_package(package)? {
            ran("apt-mark", &["auto", "--", package], 120)?;
        }
        let left: Vec<String> = marked()?
            .into_iter()
            .filter(|name| name != package)
            .collect();
        write_marked(&left)?;
    }
    Ok(())
}

fn apply(id: &str) -> Done {
    if let Some(folder) = Path::new(KEPT).parent() {
        fs::create_dir_all(folder)?;
    }
    let line = format!("GRUB_DEFAULT='{id}'\n");
    solanum_common::fs::install(Path::new(KEPT), line.as_bytes(), 0o644)?;
    ran(UPDATE_GRUB, &[], GRUB_TIME)?;
    starts(id)
}

pub fn run(call: &Call) -> Done {
    let _held = lock::changing("solanum-os")?;
    let places = Places::default();
    let release = call.args.first().map(String::as_str).unwrap_or_default();
    if !kernels::releases(&places.boot())
        .iter()
        .any(|found| found == release)
    {
        return Err(t("There's no kernel %s in /boot", &[&release]).into());
    }
    let package = kernels::package(&places, release)?;
    kernels::startable(&places, release, package.as_deref())?;
    let id = entry(release)?;
    let before = kept_now()?;
    let owned = package.is_some();
    let switched = mark_manual(package)?;
    if let Err(why) = apply(&id) {
        let why = told(why, put_back(before));
        let marks = unmark(&switched.into_iter().collect::<Vec<_>>());
        let still = |error: Box<dyn Error>| t("apt's mark stays manual: %s", &[&error]);
        return Err(told(why, marks.map_err(still)));
    }
    let kept = match owned {
        true => "The computer starts %s from now on, and apt keeps it installed",
        false => "The computer starts %s from now on",
    };
    events::send(&Event::new(Kind::Text, &t(kept, &[&release])));
    Ok(())
}
