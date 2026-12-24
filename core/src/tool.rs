use std::process::ExitCode;

use solanum_common::events::{self, Ending, Event, Kind};
use solanum_common::privilege::{self, DISMISSED, NOT_ALLOWED};
use solanum_common::words::t;

const HELPER: &str = "os";
const JSON: &str = "--json";
const EVENTS: &str = "--events";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub words: Vec<String>,
    pub json: bool,
    pub events: bool,
}

impl Asked {
    pub fn read(program: &str, all: impl Iterator<Item = String>) -> Result<Asked, String> {
        let mut asked = Asked::default();
        for arg in all {
            match arg.as_str() {
                JSON => asked.json = true,
                EVENTS => asked.events = true,
                option if option.starts_with('-') && option.len() > 1 => {
                    return Err(t("%s has no option %s", &[&program, &option]));
                }
                _ => asked.words.push(arg),
            }
        }
        Ok(asked)
    }

    pub fn words(&self) -> Vec<&str> {
        self.words.iter().map(String::as_str).collect()
    }
}

fn code(ending: &Ending) -> ExitCode {
    match ending.code {
        Some(0) if ending.ok() => ExitCode::SUCCESS,
        Some(code @ 1..=255) => ExitCode::from(code as u8),
        _ => ExitCode::FAILURE,
    }
}

fn print(event: &Event) {
    match event.kind {
        Kind::Fail | Kind::Warn => eprintln!("{}", event.text),
        Kind::Progress | Kind::Log => {}
        _ => println!("{}", event.text),
    }
}

pub fn silent(_event: &Event) -> Option<String> {
    None
}

pub fn run(
    verb: &str,
    args: &[&str],
    events: bool,
    answer: fn(&Event) -> Option<String>,
) -> Result<ExitCode, String> {
    let mut started = privilege::root(HELPER)
        .verb(verb, args)
        .run()
        .map_err(|error| t("Can't start os-helper: %s", &[&error]))?;
    if events {
        return Ok(match events::relay(started) {
            Ok(()) => ExitCode::SUCCESS,
            Err(ending) => code(&ending),
        });
    }
    let mut left = false;
    while let Some(event) = started.next() {
        if !event.kind.asks() {
            print(&event);
            continue;
        }
        let given = match left {
            true => None,
            false => answer(&event),
        };
        match given {
            Some(given) => {
                let _ = started.answer(&given);
            }
            None => {
                left = true;
                started.stop();
            }
        }
    }
    let ending = started.end();
    if !ending.ok() {
        match ending.code {
            Some(DISMISSED | NOT_ALLOWED) => eprintln!(
                "{}",
                t("No administrator allowed it, so nothing changed", &[])
            ),
            _ if !ending.errors.trim().is_empty() => eprintln!("{}", ending.errors.trim()),
            _ => {}
        }
    }
    Ok(code(&ending))
}

pub fn fail(why: &str, events: bool) -> ExitCode {
    match events {
        true => events::send(&Event::new(Kind::Fail, why)),
        false => eprintln!("{why}"),
    }
    ExitCode::FAILURE
}
