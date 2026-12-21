mod act;
mod ask;

use std::env;
use std::process::ExitCode;

use os_core::places::Places;
use os_core::state;
use solanum_common::events::{self, Event, Kind};
use solanum_common::words::{self, t};

const OPTIONS: [&str; 2] = ["--json", "--events"];
const TPM_ON: &str = "disk-tpm-on";

fn split(all: Vec<String>) -> Result<(Vec<String>, Vec<String>), String> {
    let (mut words, mut options) = (Vec::new(), Vec::new());
    for arg in all {
        if arg.starts_with('-') && arg.len() > 1 {
            if !OPTIONS.contains(&arg.as_str()) {
                return Err(t("solanum-disk has no option %s", &[&arg]));
            }
            options.push(arg);
        } else {
            words.push(arg);
        }
    }
    Ok((words, options))
}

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
    let (args, options) = match split(env::args().skip(1).collect()) {
        Ok(split) => split,
        Err(why) => {
            eprintln!("{why}");
            return usage();
        }
    };
    let has = |name: &str| options.iter().any(|option| option == name);
    let (json, events) = (has("--json"), has("--events"));
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let verb = match words.as_slice() {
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
        return fail(&absent.to_string(), events);
    }
    if let Some(why) = state.missing.filter(|_| verb == TPM_ON) {
        return fail(&why, events);
    }
    match act::run(verb, events) {
        Ok(code) => code,
        Err(why) => fail(&why, events),
    }
}

fn fail(why: &str, events: bool) -> ExitCode {
    match events {
        true => events::send(&Event::new(Kind::Fail, why)),
        false => eprintln!("{why}"),
    }
    ExitCode::FAILURE
}
