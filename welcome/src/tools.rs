use std::path::Path;
use std::thread;

use solanum_common::log;

const PROGRAMS: &str = "/usr/bin";

pub const SETTINGS: &str = "solanum-settings";
pub const THEME: &str = "solanum-theme";

pub type Command = &'static [&'static str];

pub const RECOVERY: &[Command] = &[&[SETTINGS, "open", "privacy", "privacy.recovery-check"]];
pub const NETWORK: &[Command] = &[
    &["solanum-popup", "network"],
    &[SETTINGS, "open", "network"],
];
pub const MISSING: &[Command] = &[&[SETTINGS, "open", "hardware", "hardware.undriven"]];
pub const THEMES: &[Command] = &[&[THEME]];

pub fn here(program: &str) -> bool {
    Path::new(PROGRAMS).join(program).is_file()
}

pub fn first(commands: &[Command]) -> Option<Command> {
    let mut commands = commands.iter().copied();
    commands.find(|command| command.first().is_some_and(|program| here(program)))
}

pub fn aside(work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().spawn(work) {
        log::warn(format_args!("a thread didn't start: {error}"));
    }
}
