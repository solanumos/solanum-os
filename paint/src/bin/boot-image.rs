use std::env;
use std::process::ExitCode;

use os_core::images::{self, Wants};
use os_core::places::Places;
use os_core::runs::Here;
use os_core::{bootimage, kernels, look};
use solanum_common::words::{self, t};

const PACKAGE: &str = "DEB_MAINT_PARAMS";

fn built(release: &str) -> Result<(), String> {
    let places = Places::default();
    if !kernels::releases(&places.boot()).contains(&release.to_string()) {
        return Err(t("There's no kernel %s in /boot", &[&release]));
    }
    let installed = env::var_os(PACKAGE).is_some_and(|params| !params.is_empty());
    let only = !bootimage::path(&places.boot(), release).exists();
    let wants = match installed || only {
        true => Wants::AStart,
        false => Wants::Everything,
    };
    let mut here = Here::default();
    let needs = images::needs(&places, release)?;
    if let Some(lacks) = images::build_for(&places, &mut here, &needs, wants)? {
        eprintln!("{lacks}");
    }
    let _ = look::look(&places, &mut here);
    Ok(())
}

fn main() -> ExitCode {
    words::start("solanum-os");
    let args: Vec<String> = env::args().skip(1).collect();
    let [release] = args.as_slice() else {
        eprintln!("{}", t("usage: boot-image RELEASE", &[]));
        return ExitCode::from(2);
    };
    match built(release) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
