use std::error::Error;
use std::fs;
use std::io;
use std::path::Path;

use os_core::kernels::{self, BOOT, KEPT, MENU};
use solanum_common::events::{self, Event, Kind};
use solanum_common::log;
use solanum_common::privilege::Call;
use solanum_common::run::Limit;
use solanum_common::words::t;

type Done = Result<(), Box<dyn Error>>;

const UPDATE_GRUB: &str = "update-grub";
const GRUB_TIME: u64 = 600;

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

fn menu() -> String {
    fs::read_to_string(MENU).unwrap_or_default()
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

fn put_back(before: Option<Vec<u8>>) {
    let restored = match before {
        Some(data) => solanum_common::fs::install(Path::new(KEPT), &data, 0o644),
        None => fs::remove_file(KEPT).or_else(|error| match error.kind() {
            io::ErrorKind::NotFound => Ok(()),
            _ => Err(error),
        }),
    };
    if let Err(error) = restored {
        log::error(format_args!("{KEPT} wasn't put back: {error}"));
    }
    if let Err(error) = ran(UPDATE_GRUB, &[], GRUB_TIME) {
        log::error(format_args!("after putting {KEPT} back: {error}"));
    }
}

pub fn run(call: &Call) -> Done {
    let release = call.args.first().map(String::as_str).unwrap_or_default();
    if !kernels::releases(Path::new(BOOT))
        .iter()
        .any(|found| found == release)
    {
        return Err(t("There's no kernel %s in /boot", &[&release]).into());
    }
    let id = entry(release)?;
    let before = match fs::read(KEPT) {
        Ok(data) => Some(data),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(t("Can't read %s: %s", &[&KEPT, &error]).into()),
    };
    if let Some(package) = kernels::package(release) {
        ran("apt-mark", &["manual", &package], 120)?;
    }
    if let Some(folder) = Path::new(KEPT).parent() {
        fs::create_dir_all(folder)?;
    }
    let line = format!("GRUB_DEFAULT='{id}'\n");
    solanum_common::fs::install(Path::new(KEPT), line.as_bytes(), 0o644)?;
    if let Err(why) = ran(UPDATE_GRUB, &[], GRUB_TIME).and_then(|()| starts(&id)) {
        put_back(before);
        return Err(why);
    }
    let kept = "The computer starts %s from now on, and apt keeps it installed";
    events::send(&Event::new(Kind::Text, &t(kept, &[&release])));
    Ok(())
}
