use std::error::Error;
use std::fs;
use std::io;
use std::path::Path;

use os_core::grub::Grub;
use os_core::kernels;
use os_core::places::Places;
use os_core::runs::{Here, Runs};
use solanum_common::events::{self, Event, Kind};
use solanum_common::log;
use solanum_common::privilege::Call;
use solanum_common::run::Limit;
use solanum_common::words::t;

type Done = Result<(), Box<dyn Error>>;

const MARKED: &str = "/var/lib/solanum/os/kernels-marked";

fn ran(program: &str, args: &[&str], seconds: u64) -> Done {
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

pub fn chosen(places: &Places, release: &str) -> Result<Option<String>, Box<dyn Error>> {
    if !kernels::releases(&places.boot())
        .iter()
        .any(|found| found == release)
    {
        return Err(t("There's no kernel %s in /boot", &[&release]).into());
    }
    let package = kernels::package(places, release)?;
    kernels::startable(places, release, package.as_deref())?;
    Ok(package)
}

pub fn run(call: &Call) -> Done {
    let (places, mut here) = (Places::default(), Here::default());
    here.without_apt()?;
    let release = call.args.first().map(String::as_str).unwrap_or_default();
    let package = chosen(&places, release)?;
    let mut grub = Grub {
        places: &places,
        runs: &mut here,
    };
    let id = grub.entry(release)?;
    let owned = package.is_some();
    let switched = mark_manual(package)?;
    if let Err(why) = grub.start(&id) {
        let marks = unmark(&switched.into_iter().collect::<Vec<_>>());
        let still = |error: Box<dyn Error>| t("apt's mark stays manual: %s", &[&error]);
        return Err(match marks.map_err(still) {
            Ok(()) => why,
            Err(left) => format!("{why}. {left}"),
        }
        .into());
    }
    let kept = match owned {
        true => "The computer starts %s from now on, and apt keeps it installed",
        false => "The computer starts %s from now on",
    };
    events::send(&Event::new(Kind::Text, &t(kept, &[&release])));
    Ok(())
}
