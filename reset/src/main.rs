mod lists;
mod show;

use std::env;
use std::process::ExitCode;

use solanum_common::log;
use solanum_common::words::{self, t};

use lists::Tool;

const USAGE: &str = "usage: solanum-reset list [NAME...] [--json]

Shows what each tool would put aside to go back to its defaults. Your documents,
pictures, passwords and keys never move.";

type Done = Result<ExitCode, String>;

fn picked(names: &[&str]) -> Result<Vec<Tool>, String> {
    let tools = lists::tools();
    if names.is_empty() {
        return Ok(tools);
    }
    let mut picked: Vec<Tool> = Vec::new();
    for name in names {
        let found = tools.iter().find(|tool| tool.name == *name);
        let tool = found.ok_or_else(|| t("There's no tool named %s to reset", &[name]))?;
        if !picked.contains(tool) {
            picked.push(tool.clone());
        }
    }
    Ok(picked)
}

fn list(names: &[&str], json: bool) -> Done {
    let tools = picked(names)?;
    match json {
        true => show::json(&tools),
        false => show::plain(&tools),
    }
    Ok(ExitCode::SUCCESS)
}

fn usage() -> ExitCode {
    eprintln!("{}", t(USAGE, &[]));
    ExitCode::from(2)
}

fn main() -> ExitCode {
    log::start("solanum-reset");
    words::start("os");
    let args: Vec<String> = env::args().skip(1).collect();
    let (options, words): (Vec<&str>, Vec<&str>) = args
        .iter()
        .map(String::as_str)
        .partition(|word| word.starts_with('-'));
    let json = options == ["--json"];
    if matches!(options.as_slice(), ["-h" | "--help"]) {
        println!("{}", t(USAGE, &[]));
        return ExitCode::SUCCESS;
    }
    let root = unsafe { libc::geteuid() } == 0;
    let done = match words.as_slice() {
        _ if root => Err(t(
            "solanum-reset moves your own files, so run it as yourself, not as root",
            &[],
        )),
        ["list", names @ ..] if options.is_empty() || json => list(names, json),
        _ => return usage(),
    };
    done.unwrap_or_else(|why| {
        eprintln!("solanum-reset: {why}");
        ExitCode::FAILURE
    })
}
