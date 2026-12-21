mod show;

use std::env;
use std::process::ExitCode;

use solanum_common::words::{self, t};

const OPTIONS: [&str; 1] = ["--json"];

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
    eprintln!("{}", t("usage: solanum-kernel [list] [--json]", &[]));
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
    let json = options.iter().any(|option| option == "--json");
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["list"] => show::list(json),
        _ => usage(),
    }
}
