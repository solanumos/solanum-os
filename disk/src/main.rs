mod ask;

use std::env;
use std::process::ExitCode;

use os_core::places::Places;
use os_core::state;
use os_core::tool::{self, Asked};
use solanum_common::words::{self, t};

const TPM_ON: &str = "disk-tpm-on";

fn usage() -> ExitCode {
    eprintln!(
        "{}",
        t(
            "usage: solanum-disk [status [--json] | password [--events] | key make|remove|check [--events] | tpm on|off [--events]]",
            &[]
        )
    );
    ExitCode::from(2)
}

fn status(json: bool) -> ExitCode {
    let state = state::read(&Places::default());
    match json {
        true => println!("{}", state.json()),
        false => state.lines().iter().for_each(|line| println!("{line}")),
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    words::start("solanum-os");
    let asked = match Asked::read("solanum-disk", env::args().skip(1)) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("{why}");
            return usage();
        }
    };
    let (json, events) = (asked.json, asked.events);
    let verb = match asked.words().as_slice() {
        [] | ["status"] if !events => return status(json),
        _ if json => return usage(),
        ["password"] => "disk-password",
        ["key", "make"] => "disk-key-make",
        ["key", "remove"] => "disk-key-remove",
        ["key", "check"] => "disk-key-check",
        ["tpm", "on"] => TPM_ON,
        ["tpm", "off"] => "disk-tpm-off",
        _ => return usage(),
    };
    let state = state::read(&Places::default());
    if let Err(absent) = state.root {
        return tool::fail(&absent.to_string(), events);
    }
    if let Some(why) = state.missing.filter(|_| verb == TPM_ON) {
        return tool::fail(&why, events);
    }
    match tool::run(verb, &[], events, ask::answer) {
        Ok(code) => code,
        Err(why) => tool::fail(&why, events),
    }
}
