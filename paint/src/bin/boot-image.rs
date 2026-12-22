use std::env;
use std::process::ExitCode;

use os_core::places::Places;
use os_core::runs::Here;
use os_core::{images, kernels, look};
use solanum_common::words::{self, t};

const INSIDE: &str = "DPKG_MAINTSCRIPT_PACKAGE";

fn built(release: &str) -> Result<(), String> {
    let places = Places::default();
    if !kernels::releases(&places.boot()).contains(&release.to_string()) {
        return Err(t("There's no kernel %s in /boot", &[&release]));
    }
    let mut here = match env::var_os(INSIDE) {
        Some(_) => Here::inside_apt(),
        None => Here::default(),
    };
    let needs = images::needs(&places, release)?;
    images::build(&places, &mut here, &needs)?;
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
