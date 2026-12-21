mod act;
mod show;

use std::env;
use std::process::ExitCode;

use solanum_common::events::{self, Event, Kind};
use solanum_common::words::{self, t};

const OPTIONS: [&str; 2] = ["--json", "--events"];

fn split(all: Vec<String>) -> Result<(Vec<String>, Vec<String>), String> {
    let (mut words, mut options) = (Vec::new(), Vec::new());
    for arg in all {
        if arg.starts_with('-') && arg.len() > 1 {
            if !OPTIONS.contains(&arg.as_str()) {
                return Err(t("solanum-kernel has no option %s", &[&arg]));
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
            "usage: solanum-kernel [list [--json] | keep VERSION [--events] | once VERSION [--events] | newest [--events]]",
            &[]
        )
    );
    ExitCode::from(2)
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
    let done = match words.as_slice() {
        [] | ["list"] if !events => return show::list(json),
        ["keep", release] if !json => act::choose("keep-kernel", release, events),
        ["once", release] if !json => act::choose("once-kernel", release, events),
        ["newest"] if !json => act::newest(events),
        _ => return usage(),
    };
    match done {
        Ok(code) => code,
        Err(why) if events => {
            events::send(&Event::new(Kind::Fail, &why));
            ExitCode::FAILURE
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
