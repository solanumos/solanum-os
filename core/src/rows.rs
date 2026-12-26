use solanum_common::status::Status;
use solanum_common::words::t;

use crate::answers::Field;
use crate::desk::Page;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pick,
    Text,
    Secret,
    Switch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub field: Field,
    pub kind: Kind,
    pub label: String,
    pub value: String,
    pub help: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Next,
    Look,
    Pick(String),
    Open(Page),
    Install,
    Firmware,
    Leave,
    Restart,
    Stop,
    ShowLog,
    ShowCode,
    SaveKey,
    SaveLog,
    Again,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub act: Act,
    pub label: String,
    pub value: String,
    pub help: String,
    pub chosen: Option<bool>,
    pub off: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Gap,
    Heading(String),
    Words(String),
    Loud(String),
    Fact(String, String),
    Key(String),
    Mark(Status, String),
    Bar(u64),
    Entry(Entry),
    Button(Button),
}

pub fn words(text: &str) -> Row {
    Row::Words(t(text, &[]))
}

pub fn fact(label: &str, value: &str) -> Row {
    Row::Fact(t(label, &[]), value.to_string())
}

pub fn heading(text: &str) -> Row {
    Row::Heading(t(text, &[]))
}

impl Entry {
    pub fn row(field: Field, kind: Kind, label: &str, value: &str, help: &str) -> Row {
        Row::Entry(Entry {
            field,
            kind,
            label: t(label, &[]),
            value: value.to_string(),
            help: t(help, &[]),
        })
    }

    pub fn switch(field: Field, label: &str, on: bool, help: &str) -> Row {
        let value = t(if on { "On" } else { "Off" }, &[]);
        Entry::row(field, Kind::Switch, label, &value, help)
    }
}

impl Button {
    pub fn new(act: Act, label: &str, help: &str) -> Button {
        Button {
            act,
            label: t(label, &[]),
            value: String::new(),
            help: t(help, &[]),
            chosen: None,
            off: None,
        }
    }

    pub fn row(act: Act, label: &str, help: &str) -> Row {
        Row::Button(Button::new(act, label, help))
    }

    pub fn off(mut self, why: Option<String>) -> Button {
        self.off = why;
        self
    }

    pub fn value(mut self, value: &str) -> Button {
        self.value = value.to_string();
        self
    }
}

impl Row {
    pub fn takes_keys(&self) -> bool {
        matches!(self, Row::Entry(_) | Row::Button(_))
    }
}
