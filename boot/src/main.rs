use std::env;
use std::process::ExitCode;

use os_core::grub;
use os_core::modules;
use os_core::paint::{self, Colours};
use os_core::places::Places;
use os_core::startup::{LONGEST, State};
use os_core::tool::{self, Asked};
use solanum_common::theme::Theme;
use solanum_common::words::{self, t};

const SECONDS: &str = "--seconds";
const SAME: &str = "same";

fn usage() -> ExitCode {
    eprintln!(
        "{}",
        t(
            "usage: solanum-boot [status [--json] | menu [hidden|shown] [--seconds N] [--events] | splash on|off [--events] | theme on|off [--events] | options [list [--json] | add WORD... [--events] | remove WORD... [--events]]]",
            &[]
        )
    );
    ExitCode::from(2)
}

fn seconds(args: &mut Vec<String>) -> Result<Option<String>, String> {
    let Some(at) = args.iter().position(|arg| arg == SECONDS) else {
        return Ok(None);
    };
    args.remove(at);
    let given = (at < args.len()).then(|| args.remove(at));
    let fits = |text: &String| {
        text.parse().is_ok_and(|seconds: u32| {
            (1..=LONGEST).contains(&seconds) && *text == seconds.to_string()
        })
    };
    match given.filter(fits) {
        Some(seconds) => Ok(Some(seconds)),
        None => Err(t("The seconds go from 1 to %d", &[&LONGEST])),
    }
}

fn list(state: &State) {
    let print = |title: &str, words: &[String]| {
        println!("{title}");
        words.iter().for_each(|word| println!("  {word}"));
    };
    match (&state.fault, state.choices.options.is_empty()) {
        (Some(why), _) => println!("{why}"),
        (None, true) => println!("{}", t("You added no kernel options", &[])),
        (None, false) => print(&t("Your kernel options:", &[]), &state.choices.options),
    }
    let others = state.others();
    if !others.is_empty() {
        print(&t("From GRUB's other settings:", &[]), &others);
    }
}

fn show(json: bool, all: bool) -> Result<ExitCode, String> {
    let places = Places::default();
    let state = State::read(&places)?;
    match (json, all) {
        (true, _) => {
            let mut shown = state.json();
            shown["theme"] = paint::json(&places, &Theme::current());
            println!("{shown}");
        }
        (false, true) => {
            let look = paint::line(&places, &Theme::current());
            let lines = state.lines().into_iter().chain(look);
            lines.for_each(|line| println!("{line}"));
        }
        (false, false) => list(&state),
    }
    Ok(ExitCode::SUCCESS)
}

fn change(verb: &str, args: &[&str], events: bool) -> Result<ExitCode, String> {
    State::read(&Places::default())?.yours()?;
    tool::run(verb, args, events, tool::silent)
}

fn theme(on: bool, events: bool) -> Result<ExitCode, String> {
    let places = Places::default();
    if let Some(why) = paint::missing(&places).or_else(|| grub::missing(&places)) {
        return Err(why);
    }
    let pairs = match on {
        true => Colours::of(&Theme::current()).pairs(),
        false => Vec::new(),
    };
    let pairs: Vec<&str> = pairs.iter().map(String::as_str).collect();
    tool::run("boot-theme", &pairs, events, tool::silent)
}

fn add(words: &[&str], events: bool) -> Result<ExitCode, String> {
    let places = Places::default();
    let all: Vec<String> = words.iter().map(|word| word.to_string()).collect();
    let choices = State::read(&places)?.yours()?;
    choices.with(&all, &modules::needed(&places))?;
    tool::run("boot-options-add", words, events, tool::silent)
}

fn remove(words: &[&str], events: bool) -> Result<ExitCode, String> {
    let all: Vec<String> = words.iter().map(|word| word.to_string()).collect();
    State::read(&Places::default())?.yours()?.without(&all)?;
    tool::run("boot-options-remove", words, events, tool::silent)
}

fn split<'a>(words: &[&'a str]) -> Vec<&'a str> {
    words
        .iter()
        .flat_map(|word| word.split_whitespace())
        .collect()
}

fn given<'a>(shown: &'a str, seconds: Option<&'a str>) -> Vec<&'a str> {
    std::iter::once(shown).chain(seconds).collect()
}

fn main() -> ExitCode {
    words::start("solanum-os");
    let mut args: Vec<String> = env::args().skip(1).collect();
    let read = seconds(&mut args).and_then(|seconds| {
        let asked = Asked::read("solanum-boot", args.into_iter())?;
        Ok((seconds, asked))
    });
    let (seconds, asked) = match read {
        Ok(read) => read,
        Err(why) => {
            eprintln!("{why}");
            return usage();
        }
    };
    let (json, events) = (asked.json, asked.events);
    let words = asked.words();
    let menu = words.first() == Some(&"menu");
    if json && events || seconds.is_some() && !menu {
        return usage();
    }
    let done = match words.as_slice() {
        [] | ["status"] if !events => show(json, true),
        ["options"] | ["options", "list"] if !events => show(json, false),
        _ if json => return usage(),
        ["menu"] if seconds.is_none() => return usage(),
        ["menu"] => change("boot-menu", &given(SAME, seconds.as_deref()), events),
        ["menu", shown @ ("hidden" | "shown")] => {
            change("boot-menu", &given(shown, seconds.as_deref()), events)
        }
        ["splash", on @ ("on" | "off")] => change("boot-splash", &[on], events),
        ["theme", on @ ("on" | "off")] => theme(*on == "on", events),
        ["options", "add", rest @ ..] if !split(rest).is_empty() => add(&split(rest), events),
        ["options", "remove", rest @ ..] if !split(rest).is_empty() => remove(&split(rest), events),
        _ => return usage(),
    };
    done.unwrap_or_else(|why| tool::fail(&why, events))
}
