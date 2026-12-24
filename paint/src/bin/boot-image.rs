use std::env;
use std::process::ExitCode;

use os_core::images::{self, Wants};
use os_core::places::Places;
use os_core::runs::Here;
use os_core::{bootimage, kernels, look};
use solanum_common::words::{self, t};

const PACKAGE: &str = "DEB_MAINT_PARAMS";
const AGAIN: &str = "DEBCONF_RECONFIGURE";

fn built(release: &str, installed: bool, again: bool) -> Result<(), String> {
    let places = Places::default();
    if !kernels::releases(&places.boot()).contains(&release.to_string()) {
        return Err(t("There's no kernel %s in /boot", &[&release]));
    }
    let only = !bootimage::path(&places.boot(), release).exists();
    let wants = match installed || only {
        true => Wants::AStart,
        false => Wants::Everything,
    };
    let mut here = Here::default().saying(|words| eprintln!("{words}"));
    let made = images::needs(&places, release)
        .and_then(|needs| images::build_for(&places, &mut here, &needs, wants));
    let words = made.inspect_err(|why| {
        if installed && !again {
            let _ = look::kept(&places, release, why);
        }
    })?;
    if let Some(words) = words {
        eprintln!("{words}");
    }
    let _ = look::look(&places, &mut here);
    Ok(())
}

fn main() -> ExitCode {
    words::start("solanum-os");
    let args: Vec<String> = env::args().skip(1).collect();
    let (release, kernel) = match args.as_slice() {
        [release] => (release, false),
        [release, _] => (release, true),
        _ => {
            eprintln!("{}", t("usage: boot-image RELEASE [KERNEL]", &[]));
            return ExitCode::from(2);
        }
    };
    let given = |name: &str| env::var_os(name).is_some_and(|value| !value.is_empty());
    match built(release, given(PACKAGE) || kernel, given(AGAIN)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
