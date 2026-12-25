use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;

use os_core::drivers::{self, Driver, MODPROBE, OURS, POWER, POWER_FILE, SOURCE, SOURCES};
use os_core::graphics::{self, Aside, Graphics};
use os_core::grub::Grub;
use os_core::images::{self, Wants};
use os_core::places::Places;
use os_core::runs::{Here, Runs};
use os_core::{kernels, look};
use solanum_common::apt::Run;
use solanum_common::events::{self, Event, Kind};
use solanum_common::lock::{self, Held};
use solanum_common::privilege::Call;
use solanum_common::run::Limit;
use solanum_common::words::t;

const KERNEL: &str = "linux-image-amd64";
const BUILDING: u64 = 60 * 60;
const PURGING: u64 = 10 * 60;
const ASKING: u64 = 60;
const LAST: usize = 20;
const SHAPE: &str = "${binary:Package}\\t${Package}\\t${Maintainer}\\t${db:Status-Status}\\n";
const GONE: &str = "\tnot-installed";
const KEPT: &str = "\tconfig-files";

type Changed = Result<(), Box<dyn Error>>;

fn say(kind: Kind, text: &str) {
    events::send(&Event::new(kind, text));
}

fn failed(place: &Path) -> impl Fn(io::Error) -> String + '_ {
    |error| t("Can't change %s: %s", &[&place.display(), &error])
}

fn held() -> Result<Held, String> {
    lock::changing("solanum-os").map_err(|busy| busy.to_string())
}

fn unlinked(place: &Path) -> Result<(), String> {
    match fs::remove_file(place) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(place)(error)),
        _ => Ok(()),
    }
}

fn apt(run: Run) -> Changed {
    run.run(|event| events::send(&event), events::stopped)?;
    Ok(())
}

fn refreshed() -> Changed {
    let heard = |mut event: Event| {
        if event.kind == Kind::Fail {
            event.kind = Kind::Warn;
        }
        events::send(&event);
    };
    match Run::new().update().run(heard, events::stopped) {
        Err(ending) if ending.stopped => Err(ending.into()),
        _ => Ok(()),
    }
}

fn ran(seconds: u64, program: &str, args: &[&str]) -> Result<String, String> {
    let done = Limit::secs(seconds).english().capture(program, args);
    let done = done.map_err(|error| t("Can't start %s: %s", &[&program, &error]))?;
    match done.ok() {
        true => Ok(done.text()),
        false => Err(t("%s failed: %s", &[&program, &done.errors().trim()])),
    }
}

fn found(left: impl Fn(&str) -> bool) -> Result<Vec<String>, String> {
    let all = ran(ASKING, "dpkg-query", &["-W", "-f", SHAPE])?;
    let here = |line: &&str| !line.ends_with(GONE) && left(line);
    let lines: Vec<&str> = all.lines().filter(here).collect();
    Ok(drivers::in_the_way(&lines.join("\n")))
}

fn out() -> Changed {
    let native = |name: &String| !name.contains(':');
    let bare = |name: String| name.trim_end_matches(":amd64").to_string();
    let there = found(|line| !line.ends_with(KEPT))?;
    let names: Vec<String> = there.into_iter().map(bare).filter(native).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    if !names.is_empty() {
        apt(Run::new().remove(&names))?;
    }
    let rest = found(|_| true)?;
    if !rest.is_empty() {
        let purged: Vec<&str> = ["--purge"]
            .into_iter()
            .chain(rest.iter().map(String::as_str))
            .collect();
        ran(PURGING, "dpkg", &purged)?;
    }
    unlinked(&Path::new(SOURCES).join(SOURCE))?;
    unlinked(&Path::new(MODPROBE).join(POWER_FILE))?;
    Ok(())
}

fn forget(places: &Places) -> Result<(), String> {
    for name in ["failed", "tried", "good"] {
        unlinked(&places.driver_notes().join(name))?;
    }
    Ok(())
}

fn settled(places: &Places, releases: &[String]) -> Result<(), String> {
    let mut here = Here::default();
    here.begin()?;
    for release in releases {
        let words = "Building the boot image for Linux %s";
        say(Kind::Busy, &t(words, &[release]));
        let made = images::needs(places, release)
            .and_then(|needs| images::build_for(places, &mut here, &needs, Wants::AStart));
        match made {
            Ok(None) => {}
            Ok(Some(note)) => say(Kind::Note, &note),
            Err(why) => say(Kind::Warn, &why),
        }
    }
    say(Kind::Busy, &t("Making GRUB's menu again", &[]));
    let mut grub = Grub {
        places,
        runs: &mut here,
    };
    grub.update()?;
    let _ = look::look(places, &mut here);
    Ok(())
}

fn told(places: &Places, version: &str) {
    let place = places.driver_source().join(version).join("build/make.log");
    let text = kernels::text(&place).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let last = lines.iter().skip(lines.len().saturating_sub(LAST));
    last.for_each(|line| say(Kind::Log, line));
}

fn unbuilt(places: &Places, kernel: &str) -> String {
    let version = Graphics::read(places).version.unwrap_or_default();
    told(places, &version);
    let words = "NVIDIA's driver %s doesn't build for Linux %s, so nouveau stays";
    t(words, &[&version, &kernel])
}

fn installed(places: &Places, now: &Graphics) -> Changed {
    let source = Path::new(SOURCES).join(SOURCE);
    unlinked(&source)?;
    symlink(OURS, &source).map_err(failed(&source))?;
    if drivers::two_makers(&now.cards) {
        let power = Path::new(MODPROBE).join(POWER_FILE);
        solanum_common::fs::install(&power, POWER.as_bytes(), 0o644).map_err(failed(&power))?;
    }
    refreshed()?;
    let mut names = vec![KERNEL];
    names.extend(Driver::Nvidia.packages());
    let plan = Run::new().install(&names).simulate();
    let plan = plan.map_err(|error| t("NVIDIA's driver can't be had now: %s", &[&error]))?;
    if !plan.remove.is_empty() {
        let words = "NVIDIA's driver would take %s out, so nothing changed";
        return Err(t(words, &[&plan.remove.join(", ")]).into());
    }
    apt(Run::new().install(&names))?;
    match graphics::built(places).is_empty() {
        true => Err(unbuilt(places, &now.kernel).into()),
        false => Ok(()),
    }
}

fn again(places: &Places, now: &Graphics) -> Changed {
    if now.aside == Some(Aside::Unbuilt) {
        let words = "Building NVIDIA's driver for Linux %s";
        say(Kind::Busy, &t(words, &[&now.kernel]));
        let args = ["autoinstall", "-k", &now.kernel];
        let _ = Limit::secs(BUILDING).english().capture("dkms", &args);
        if !kernels::driven(places, &now.kernel) {
            return Err(unbuilt(places, &now.kernel).into());
        }
        settled(places, std::slice::from_ref(&now.kernel))?;
    }
    Ok(forget(places)?)
}

fn nvidia(places: &Places) -> Changed {
    let now = Graphics::read(places);
    now.fits()?;
    if now.version.is_some() {
        again(places, &now)?;
    } else {
        let held = held()?;
        let done = installed(places, &now);
        if let Err(why) = &done {
            say(Kind::Busy, &t("Taking NVIDIA's driver out again", &[]));
            let words =
                "%s. Taking it out again failed too: %s, so parts of it may still be installed";
            out().map_err(|left| t(words, &[why, &left]))?;
        }
        drop(held);
        done?;
        forget(places)?;
        settled(places, &graphics::built(places))?;
    }
    let version = Graphics::read(places).version.unwrap_or_default();
    let words = "NVIDIA's driver %s is ready. Restart to use it. If the screen stays black then, hold the power button until the computer is off, and switch it on again. It then uses nouveau";
    say(Kind::Text, &t(words, &[&version]));
    Ok(())
}

fn nouveau(places: &Places) -> Changed {
    let held = held()?;
    out()?;
    drop(held);
    forget(places)?;
    let kernel = Graphics::read(places).kernel;
    let images: Vec<String> = Some(kernel)
        .filter(|name| !name.is_empty())
        .into_iter()
        .collect();
    settled(places, &images)?;
    say(
        Kind::Text,
        &t(
            "nouveau, the open-source driver, is ready. Restart to use it",
            &[],
        ),
    );
    Ok(())
}

pub fn run(call: &Call) -> Changed {
    let places = Places::default();
    match call.args.first().map(String::as_str) {
        Some("nvidia") => nvidia(&places),
        _ => nouveau(&places),
    }
}
