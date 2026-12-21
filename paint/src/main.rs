use std::env;
use std::process::ExitCode;

use os_core::paint;
use os_core::places::Places;
use os_core::runs::Here;
use solanum_common::words::{self, t};

fn main() -> ExitCode {
    words::start("solanum-os");
    if env::args().len() > 1 {
        eprintln!("{}", t("usage: boot-look", &[]));
        return ExitCode::from(2);
    }
    match paint::afresh(&Places::default(), &mut Here::default()) {
        Ok(changed) => {
            if changed {
                println!("changed");
            }
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!(
                "{}",
                t("The boot menu and the splash aren't painted: %s", &[&why])
            );
            ExitCode::FAILURE
        }
    }
}
