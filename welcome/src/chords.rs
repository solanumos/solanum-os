use solanum_common::log;
use solanum_common::sway::{self, Event, EventType, Fallible, Sway};

use crate::tools::aside;

pub const CLOSE: &str = "kill";
const FOCUSED: &str = "[con_id=__focused__]";
const MATTER: [&str; 6] = [
    "solanum-launcher apps",
    "solanum-terminal",
    CLOSE,
    "solanum-software",
    "solanum-launcher menu",
    "solanum-keys",
];
const SPOKEN: [(&str, &str); 2] = [("Return", "Enter"), ("Escape", "Esc")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    pub name: String,
    pub keys: Vec<String>,
    pub command: String,
}

fn bare(command: &str) -> &str {
    let command = command.trim();
    let command = command.strip_prefix(FOCUSED).unwrap_or(command).trim();
    command.strip_prefix("exec ").unwrap_or(command).trim()
}

fn spoken(key: &str) -> String {
    let found = SPOKEN.iter().find(|(name, _)| *name == key);
    found.map_or(key, |(_, word)| *word).to_string()
}

pub fn matter() -> Vec<Chord> {
    let bindings = sway::bindings();
    let found = MATTER.iter().filter_map(|command| {
        let mut all = bindings.iter();
        let binding = all.find(|binding| bare(&binding.command) == *command)?;
        Some(Chord {
            name: binding.name.clone(),
            keys: binding.chord.split('+').map(spoken).collect(),
            command: binding.command.clone(),
        })
    });
    found.collect()
}

impl Chord {
    pub fn runs(&self, command: &str) -> bool {
        bare(&self.command) == bare(command)
    }

    pub fn run(&self) {
        let command = self.command.clone();
        aside(move || {
            let done = Sway::connect().and_then(|mut sway| sway.run(&command));
            if let Err(error) = done {
                log::warn(format_args!("{command} didn't run: {error}"));
            }
        });
    }
}

fn heard(tell: &impl Fn(String)) -> Fallible<()> {
    let events = Sway::connect()?.events(&[EventType::Binding])?;
    for event in events {
        if let Event::Binding(event) = event {
            tell(event.binding.command);
        }
    }
    Ok(())
}

pub fn follow(tell: impl Fn(String) + Send + 'static) {
    aside(move || {
        if let Err(error) = heard(&tell) {
            log::warn(format_args!("the keys can't be followed: {error}"));
        }
    });
}
