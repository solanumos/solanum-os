mod show;

use std::env;
use std::process::ExitCode;

use os_core::kernels;
use os_core::places::Places;
use os_core::tool::{self, Asked};
use solanum_common::words::{self, t};

fn choose(verb: &str, release: &str, events: bool) -> Result<ExitCode, String> {
    if !kernels::read(&Places::default())?.has(release) {
        return Err(t(
            "There's no kernel %s in /boot. solanum-kernel list shows the ones there are",
            &[&release],
        ));
    }
    tool::run(verb, &[release], events, tool::silent)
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
    let asked = match Asked::read("solanum-kernel", env::args().skip(1)) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("{why}");
            return usage();
        }
    };
    let (json, events) = (asked.json, asked.events);
    let done = match asked.words().as_slice() {
        [] | ["list"] if !events => return show::list(json),
        ["keep", release] if !json => choose("keep-kernel", release, events),
        ["once", release] if !json => choose("once-kernel", release, events),
        ["newest"] if !json => tool::run("newest-kernel", &[], events, tool::silent),
        _ => return usage(),
    };
    done.unwrap_or_else(|why| tool::fail(&why, events))
}
