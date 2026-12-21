use std::process::ExitCode;

use solanum_common::events::{self, Ending, Event, Kind};
use solanum_common::privilege::{self, DISMISSED, NOT_ALLOWED};
use solanum_common::words::t;

use crate::ask;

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

pub fn run(verb: &str, events: bool) -> Result<ExitCode, String> {
    let mut started = privilege::root("os")
        .verb(verb, &[])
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
        let answer = match left {
            true => None,
            false => ask::answer(&event),
        };
        match answer {
            Some(answer) => {
                let _ = started.answer(&answer);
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
