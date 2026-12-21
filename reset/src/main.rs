mod aside;
mod lists;
mod settle;
mod show;
mod time;

use std::env;
use std::process::ExitCode;

use solanum_common::events::{self, Event, Kind};
use solanum_common::words::{self, t};
use solanum_common::{log, paths};

use aside::{DAYS, Kept, Record};
use lists::Tool;

const USAGE: &str = "usage: solanum-reset list [NAME...] [--json]
       solanum-reset NAME... [--events]
       solanum-reset all [--events]
       solanum-reset undo [--events]
       solanum-reset tidy

Puts a tool back to its defaults: your own files for it move aside, and the tool
reads its settings again. list shows what each tool would put aside. all resets
every tool, the theme, the fonts and the pointer. What moves is kept for 30 days
in ~/.local/share/solanum/reset, and undo puts the last reset back. tidy deletes
what's older. Your documents, pictures, passwords and keys never move.";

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

fn aside_words(kept: &Kept, tool: &Tool, yours: &[String]) -> (Kind, String) {
    let held = kept.held();
    let under = |list: &[String], path: &str| list.iter().any(|folder| lists::within(path, folder));
    let moved: Vec<String> = yours
        .iter()
        .filter(|path| under(&held, path))
        .cloned()
        .collect();
    let stayed = yours
        .iter()
        .any(|path| under(&kept.record.moved, path) && !under(&held, path));
    let label = tool.label();
    let count = show::count(&moved, &kept.home());
    match (moved.is_empty(), stayed) {
        (true, false) => (Kind::Ok, t("%s: nothing put aside", &[&label])),
        (false, false) => (Kind::Ok, t("%s: %s put aside", &[&label, &count])),
        (true, true) => (
            Kind::Warn,
            t("%s: nothing put aside, it stays as it was", &[&label]),
        ),
        (false, true) => (
            Kind::Warn,
            t(
                "%s: %s put aside, the rest stays as it was",
                &[&label, &count],
            ),
        ),
    }
}

fn put_aside(kept: &Kept, tools: &[Tool], teller: &mut Teller) {
    let yours: Vec<Vec<String>> = tools.iter().map(Tool::yours).collect();
    let problems = kept.take();
    let stopped = settle::tell_systemd(&kept.record.moved, "stop", &kept.record.units);
    for (tool, yours) in tools.iter().zip(&yours) {
        let (kind, words) = aside_words(kept, tool, yours);
        teller.say(kind, &words);
    }
    teller.problems(&problems);
    teller.problems(&stopped);
}

fn recorded<T>(
    wanted: bool,
    read: fn() -> Result<T, String>,
    problems: &mut Vec<String>,
) -> Option<T> {
    match wanted.then(read)? {
        Ok(value) => Some(value),
        Err(why) => {
            problems.push(why);
            None
        }
    }
}

fn reset_words(failed: bool) -> String {
    match failed {
        false => t(
            "Back to the defaults. What was yours is kept for %d days: solanum-reset undo puts it back",
            &[&DAYS],
        ),
        true => t(
            "Not all of it is back to the defaults, as said above. What moved is kept for %d days: solanum-reset undo puts it back",
            &[&DAYS],
        ),
    }
}

fn reset(names: &[&str], teller: &mut Teller) -> Done {
    let tools = picked(names)?;
    let all = names.is_empty();
    let _held = aside::lock()?;
    aside::tidy(None);
    let mut problems = Vec::new();
    let asked = all || names.contains(&settle::THEMES);
    let theme = recorded(asked, settle::theme, &mut problems);
    let settings = recorded(all, settle::settings, &mut problems);
    let unthemed = asked && theme.is_none();
    let tools: Vec<Tool> = tools
        .into_iter()
        .filter(|tool| !unthemed || tool.name != settle::THEMES)
        .collect();
    let moved = lists::apart(tools.iter().flat_map(Tool::yours).collect());
    let plain = theme
        .as_deref()
        .is_none_or(|theme| theme == settle::DEFAULT);
    if moved.is_empty() && !all && plain {
        let words = match problems.is_empty() {
            true => t("Nothing of yours is there, so nothing changed", &[]),
            false => t("Nothing changed", &[]),
        };
        teller.problems(&problems);
        teller.say(Kind::Skip, &words);
        return Ok(teller.code());
    }
    let (themed, cleared) = (theme.is_some(), settings.is_some());
    let kept = Kept::start(Record {
        tools: tools.iter().map(|tool| tool.name.clone()).collect(),
        units: settle::running(&moved),
        settings: settings.unwrap_or_default(),
        moved,
        theme: theme.unwrap_or_default(),
        ..Record::default()
    })?;
    put_aside(&kept, &tools, teller);
    teller.problems(&problems);
    if cleared {
        teller.problems(&settle::clear_settings().into_iter().collect::<Vec<_>>());
    }
    let theme = themed.then_some(settle::DEFAULT);
    teller.problems(&settle::tools(&kept.record.tools, theme));
    log::info(format_args!("reset {}", kept.record.tools.join(", ")));
    teller.say(Kind::Result, &reset_words(teller.failed));
    Ok(teller.code())
}

fn keep_since(last: &Kept, back: &[String], teller: &mut Teller) -> Result<(), String> {
    let home = paths::home();
    let there = |path: &&String| home.join(path).symlink_metadata().is_ok();
    let now: Vec<String> = back.iter().filter(there).cloned().collect();
    if now.is_empty() {
        return Ok(());
    }
    let record = Record {
        tools: last.record.tools.clone(),
        moved: now,
        replaced: true,
        ..Record::default()
    };
    let replaced = Kept::start(record)?;
    teller.problems(&replaced.take());
    if replaced.held().is_empty() {
        return Ok(());
    }
    let folder = replaced.folder.strip_prefix(&home);
    let folder = folder.unwrap_or(&replaced.folder).display();
    teller.say(
        Kind::Note,
        &t(
            "What was there since is in ~/%s for %d days",
            &[&folder, &DAYS],
        ),
    );
    Ok(())
}

fn undo(teller: &mut Teller) -> Done {
    let _held = aside::lock()?;
    let last = aside::last();
    aside::tidy(last.as_ref().map(|last| last.folder.as_path()));
    let last = last.ok_or_else(|| t("There's no reset to put back", &[]))?;
    let back = last.held();
    keep_since(&last, &back, teller)?;
    let problems = last.give();
    let started = settle::tell_systemd(&back, "start", &last.record.units);
    teller.problems(&problems);
    teller.problems(&started);
    teller.problems(&settle::give_settings(&last.record.settings));
    let theme = Some(last.record.theme.as_str()).filter(|theme| !theme.is_empty());
    teller.problems(&settle::tools(&last.record.tools, theme));
    if last.held().is_empty() {
        if let Err(error) = last.forget() {
            log::warn(format_args!("{} stays: {error}", last.folder.display()));
        }
    }
    let when = time::when(last.record.at);
    let names = last.record.tools.join(", ");
    log::info(format_args!("put back {names}"));
    let words = match teller.failed {
        false => t(
            "Your settings are as they were before the reset of %s: %s",
            &[&when, &names],
        ),
        true => t(
            "Not all your settings are as they were before the reset of %s, as said above: %s",
            &[&when, &names],
        ),
    };
    teller.say(Kind::Result, &words);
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
    aside::tidy(None);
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
        ["undo"] if options.is_empty() || events => undo(&mut teller),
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
