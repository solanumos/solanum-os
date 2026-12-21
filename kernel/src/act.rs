use std::process::ExitCode;

use os_core::kernels;
use os_core::places::Places;
use solanum_common::events::{self, Ending, Event, Kind};
use solanum_common::privilege::{self, DISMISSED, NOT_ALLOWED};
use solanum_common::words::t;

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

pub fn choose(verb: &str, release: &str, events: bool) -> Result<ExitCode, String> {
    if !kernels::read(&Places::default())?.has(release) {
        return Err(t(
            "There's no kernel %s in /boot. solanum-kernel list shows the ones there are",
            &[&release],
        ));
    }
    run(verb, &[release], events)
}

pub fn newest(events: bool) -> Result<ExitCode, String> {
    run("newest-kernel", &[], events)
}

fn run(verb: &str, args: &[&str], events: bool) -> Result<ExitCode, String> {
    let started = privilege::root("os")
        .verb(verb, args)
        .run()
        .map_err(|error| t("Can't start os-helper: %s", &[&error]))?;
    if events {
        return Ok(match events::relay(started) {
            Ok(()) => ExitCode::SUCCESS,
            Err(ending) => code(&ending),
        });
    }
    let mut started = started;
    for event in started.by_ref() {
        print(&event);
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
