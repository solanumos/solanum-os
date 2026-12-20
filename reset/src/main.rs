mod aside;
mod lists;
mod settle;
mod show;
mod time;

use std::env;
use std::process::ExitCode;

use solanum_common::events::{self, Event, Kind};
use solanum_common::log;
use solanum_common::words::{self, t};

use aside::{DAYS, Kept, Record};
use lists::Tool;

const USAGE: &str = "usage: solanum-reset list [NAME...] [--json]
       solanum-reset NAME... [--events]
       solanum-reset all [--events]
       solanum-reset tidy

Puts a tool back to its defaults: your own files for it move aside, and the tool
reads its settings again. list shows what each tool would put aside. all resets
every tool, the theme, the fonts and the pointer. What moves is kept for 30 days
in ~/.local/share/solanum/reset; tidy deletes what's older. Your documents, pictures, passwords and keys never move.";

type Done = Result<ExitCode, String>;

struct Teller {
    events: bool,
    failed: bool,
}

impl Teller {
    fn say(&self, kind: Kind, text: &str) {
        match kind {
            _ if self.events => events::send(&Event::new(kind, text)),
            Kind::Warn | Kind::Fail => eprintln!("{text}"),
            _ => println!("{text}"),
        }
    }

    fn problems(&mut self, problems: &[String]) {
        self.failed |= !problems.is_empty();
        for problem in problems {
            log::warn(problem);
            self.say(Kind::Warn, problem);
        }
    }

    fn code(&self) -> ExitCode {
        match self.failed {
            true => ExitCode::FAILURE,
            false => ExitCode::SUCCESS,
        }
    }
}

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

fn aside_words(kept: &Kept, tool: &Tool, yours: &[String]) -> String {
    let held = kept.held();
    let moved = |path: &&String| held.iter().any(|folder| lists::within(path, folder));
    let moved: Vec<String> = yours.iter().filter(moved).cloned().collect();
    match moved.as_slice() {
        [] => t("%s: nothing put aside", &[&tool.label()]),
        _ => {
            let count = show::count(&moved, &kept.home());
            t("%s: %s put aside", &[&tool.label(), &count])
        }
    }
}

fn reset(names: &[&str], teller: &mut Teller) -> Done {
    let tools = picked(names)?;
    let all = names.is_empty();
    let _held = aside::lock()?;
    aside::tidy();
    let moved = lists::apart(tools.iter().flat_map(Tool::yours).collect());
    let themed = all || names.contains(&settle::THEMES);
    let theme = match themed {
        true => settle::theme(),
        false => String::new(),
    };
    if moved.is_empty() && !all && (!themed || theme == settle::DEFAULT) {
        teller.say(
            Kind::Skip,
            &t("Nothing of yours is there, so nothing changed", &[]),
        );
        return Ok(ExitCode::SUCCESS);
    }
    let kept = Kept::start(Record {
        tools: tools.iter().map(|tool| tool.name.clone()).collect(),
        units: settle::running(&moved),
        settings: if all { settle::settings() } else { Vec::new() },
        moved,
        theme,
        ..Record::default()
    })?;
    let yours: Vec<Vec<String>> = tools.iter().map(Tool::yours).collect();
    let problems = kept.take();
    settle::tell_systemd(&kept.record.moved, "stop", &kept.record.units);
    for (tool, yours) in tools.iter().zip(&yours) {
        teller.say(Kind::Ok, &aside_words(&kept, tool, yours));
    }
    teller.problems(&problems);
    if all {
        teller.problems(&settle::clear_settings().into_iter().collect::<Vec<_>>());
    }
    let theme = themed.then_some(settle::DEFAULT);
    teller.problems(&settle::tools(&kept.record.tools, theme));
    log::info(format_args!("reset {}", kept.record.tools.join(", ")));
    teller.say(
        Kind::Result,
        &t(
            "Back to the defaults. What was yours is kept for %d days in ~/.local/share/solanum/reset",
            &[&DAYS],
        ),
    );
    Ok(teller.code())
}

fn list(names: &[&str], json: bool) -> Done {
    let tools = picked(names)?;
    match json {
        true => show::json(&tools),
        false => show::plain(&tools),
    }
    Ok(ExitCode::SUCCESS)
}

fn tidy() -> Done {
    let _held = aside::lock()?;
    aside::tidy();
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
    let (json, events) = (options == ["--json"], options == ["--events"]);
    if matches!(options.as_slice(), ["-h" | "--help"]) {
        println!("{}", t(USAGE, &[]));
        return ExitCode::SUCCESS;
    }
    let root = unsafe { libc::geteuid() } == 0;
    let mut teller = Teller {
        events,
        failed: false,
    };
    let done = match words.as_slice() {
        _ if root => Err(t(
            "solanum-reset moves your own files, so run it as yourself, not as root",
            &[],
        )),
        ["list", names @ ..] if options.is_empty() || json => list(names, json),
        ["tidy"] if options.is_empty() => tidy(),
        ["all"] if options.is_empty() || events => reset(&[], &mut teller),
        [_, ..] if options.is_empty() || events => reset(&words, &mut teller),
        _ => return usage(),
    };
    done.unwrap_or_else(|why| {
        match events {
            true => teller.say(Kind::Fail, &why),
            false => eprintln!("solanum-reset: {why}"),
        }
        ExitCode::FAILURE
    })
}
