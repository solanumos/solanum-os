use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use solanum_common::events::Event;
use solanum_common::run::Output;

use crate::answers::Wishes;
use crate::commands::Command;
use crate::holds::Holds;
use crate::layout::Ids;
use crate::report::Seen;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Erase {
    No,
    Begun,
    Done,
}

pub trait Hands {
    fn look(&mut self, wishes: &Wishes) -> Result<Seen, String>;

    fn ids(&mut self) -> Result<Ids, String>;

    fn missing(&mut self, programs: &BTreeSet<String>) -> Vec<String>;

    fn pin(&mut self, device: &str) -> io::Result<()>;

    fn free(&mut self, device: &str) -> io::Result<()>;

    fn mounted(&mut self, place: &str) -> bool;

    fn holds(&mut self) -> Holds;

    fn there(&mut self, device: &str) -> bool;

    fn stick_gone(&mut self) -> bool;

    fn run(
        &mut self,
        command: &Command,
        input: Option<Vec<u8>>,
        heard: &mut dyn FnMut(&str),
    ) -> Result<Output, String>;

    fn read(&mut self, path: &str) -> Result<String, String>;

    fn write(&mut self, path: &str, text: &str, mode: u32) -> Result<(), String>;

    fn link(&mut self, path: &str, to: &str) -> Result<(), String>;

    fn remove(&mut self, folder: &str, start: &str) -> Result<(), String>;

    fn modules(&mut self, release: &str, root: &str) -> Result<Vec<String>, String>;

    fn if_it_breaks(&mut self, undo: &[Command], erase: Erase);

    fn keep(&mut self, from: &Path, folder: &str) -> Result<(), String>;
}

pub fn ran(hands: &mut dyn Hands, command: &Command, input: Option<Vec<u8>>) -> Result<(), String> {
    let output = hands.run(command, input, &mut |_| {})?;
    let errors = output.errors();
    match output.ok() {
        true => Ok(()),
        false => Err(errors.trim().lines().last().unwrap_or_default().to_string()),
    }
}

pub trait Face {
    fn say(&mut self, event: &Event);

    fn stopped(&mut self) -> bool;
}
