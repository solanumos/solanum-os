use std::env;
use std::process::ExitCode;

use os_core::guard::Wiping;
use solanum_common::words::{self, t};
use solanum_os::{face, plan};

const USAGE: &str = "usage: solanum-os, or solanum-os plan --json [--lsblk FILE [--sfdisk FILE] [--pvs FILE] [--lspci FILE] [--cmdline FILE] [--livedev DEVICE]] <REQUEST";

#[global_allocator]
static MEMORY: Wiping = Wiping;

fn told(done: Result<(), String>) -> ExitCode {
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    words::start("solanum-os");
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        return told(face::open());
    }
    let given = match args.split_first() {
        Some((verb, options)) if verb == "plan" => plan::Given::of(options),
        _ => None,
    };
    let Some(given) = given else {
        eprintln!("{}", t(USAGE, &[]));
        return ExitCode::from(2);
    };
    told(plan::run(&given))
}
