mod plan;

use std::env;
use std::process::ExitCode;

use solanum_common::words::{self, t};

const USAGE: &str = "usage: solanum-os plan --json [--lsblk FILE [--sfdisk FILE] [--pvs FILE] [--lspci FILE] [--cmdline FILE] [--livedev DEVICE]] <REQUEST";

fn main() -> ExitCode {
    words::start("solanum-os");
    let args: Vec<String> = env::args().skip(1).collect();
    let given = match args.split_first() {
        Some((verb, options)) if verb == "plan" => plan::Given::of(options),
        _ => None,
    };
    let Some(given) = given else {
        eprintln!("{}", t(USAGE, &[]));
        return ExitCode::from(2);
    };
    match plan::run(&given) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
