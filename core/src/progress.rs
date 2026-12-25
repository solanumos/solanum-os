use solanum_common::events::{Event, Kind};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::apply::{self, DISK, KEY, LOG};
use crate::live::Block;
use crate::plan;
use crate::recovery;

const KEPT: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub title: String,
    pub status: Status,
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Done,
    Failed,
    Refused,
    Stopped,
    Unheard,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub marks: Vec<Mark>,
    pub begun: usize,
    pub percent: Option<u64>,
    pub log: Vec<String>,
    pub notes: Vec<(Status, String)>,
    pub words: Vec<String>,
    pub disk: String,
    pub packed: bool,
    pub stopping: bool,
    pub end: Option<End>,
    blamed: Option<usize>,
    key: String,
}

impl Progress {
    pub fn begin() -> Progress {
        let mark = |title: String| Mark {
            title,
            status: Status::NotRun,
            why: String::new(),
        };
        Progress {
            marks: plan::titles().into_iter().map(mark).collect(),
            ..Progress::default()
        }
    }

    pub fn key(&self) -> Option<&str> {
        (!self.key.is_empty()).then_some(self.key.as_str())
    }

    pub fn running(&self) -> Option<usize> {
        let running = |mark: &Mark| mark.status == Status::Running;
        self.marks.iter().position(running)
    }

    fn mark(&mut self, event: &Event, status: Status) -> bool {
        let number = event.items.first().and_then(|item| item.parse().ok());
        let at = number.and_then(|number: usize| number.checked_sub(1));
        let found = at.and_then(|at| Some((at, self.marks.get_mut(at)?)));
        let Some((at, mark)) = found else {
            return false;
        };
        mark.status = status;
        mark.title.clone_from(&event.text);
        if !matches!(status, Status::Fail | Status::NotRun) {
            self.percent = None;
        }
        self.begun = self.begun.max(at + 1);
        self.blamed = matches!(status, Status::Warn | Status::Fail).then_some(at);
        true
    }

    fn remember(&mut self, text: &str) {
        self.log.extend(text.lines().map(str::to_string));
        let extra = self.log.len().saturating_sub(KEPT);
        self.log.drain(..extra);
    }

    fn note(&mut self, status: Status, text: &str) {
        self.remember(text);
        let blamed = self.blamed.take().and_then(|at| self.marks.get_mut(at));
        let failed = blamed
            .as_ref()
            .is_some_and(|mark| mark.status == Status::Fail);
        if let Some(mark) = blamed {
            mark.why = text.to_string();
        }
        let status = if failed { Status::Fail } else { status };
        self.notes.push((status, text.to_string()));
    }

    fn result(&mut self, event: &Event) {
        let given = event.items.first().cloned().unwrap_or_default();
        match event.text.as_str() {
            KEY if recovery::valid(&given) => self.key = given,
            DISK => {
                self.disk = given;
                self.words.clear();
            }
            LOG => self.packed = true,
            _ => {}
        }
    }

    pub fn heard(&mut self, event: &Event) {
        match event.kind {
            Kind::Busy => {
                self.mark(event, Status::Running);
            }
            Kind::Ok => {
                self.mark(event, Status::Pass);
            }
            Kind::Skip => {
                self.mark(event, Status::NotRun);
            }
            Kind::Warn => {
                if !self.mark(event, Status::Warn) {
                    self.note(Status::Warn, &event.text);
                }
            }
            Kind::Fail => {
                if !self.mark(event, Status::Fail) {
                    self.note(Status::Fail, &event.text);
                }
            }
            Kind::Progress => self.percent = Some(event.done * 100 / event.total.max(1)),
            Kind::Log => self.remember(&event.text),
            Kind::Note => self.note(Status::Warn, &event.text),
            Kind::Text => {
                self.remember(&event.text);
                self.words.push(event.text.clone());
            }
            Kind::Result => self.result(event),
            _ => {}
        }
    }

    pub fn ended(&mut self, code: Option<i32>, errors: &str) {
        let end = match code.and_then(|code| u8::try_from(code).ok()) {
            Some(apply::DONE) => End::Done,
            Some(apply::FAILED) if self.failed().is_some() => End::Failed,
            Some(apply::STOPPED) => End::Stopped,
            Some(apply::REFUSED) if !self.notes.is_empty() => End::Refused,
            _ => End::Unheard,
        };
        if let Some(at) = self.running() {
            self.marks[at].status = Status::Fail;
        }
        if end == End::Unheard {
            let last = errors.trim().lines().last().unwrap_or_default();
            let words = "The program that installs ended without saying how it went: %s";
            let last = match last {
                "" => t("it gave no reason", &[]),
                last => last.to_string(),
            };
            self.note(Status::Fail, &t(words, &[&last]));
        }
        if end != End::Done {
            self.key.clear();
        }
        self.end = Some(end);
    }

    pub fn stick_gone(&self) -> bool {
        let gone = (Status::Fail, Block::Gone.words());
        self.notes.contains(&gone)
    }

    pub fn failed(&self) -> Option<&Mark> {
        self.marks.iter().find(|mark| mark.status == Status::Fail)
    }
}
