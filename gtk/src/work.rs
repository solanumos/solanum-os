use std::sync::mpsc::{self, Sender};
use std::thread;

use os_core::confirm::Confirm;
use os_core::desk::{Lists, Look};
use os_core::disks::Stick;
use os_core::here::Here;
use os_core::keymap::{self, Keymap};
use os_core::report::Report;
use os_core::sticks::{self, Save};
use os_core::talk::{self, Heard, Talk};
use solanum_common::words::t;

#[derive(Clone)]
pub enum Work {
    Look(Look),
    Keyboard(usize, String),
    Install(String),
    Stop,
    Confirm(Confirm),
    Restart(bool),
    Sticks(&'static str, String),
    Save(&'static str, Save),
}

pub enum Told {
    Listed(Box<Lists>),
    Looked(Box<(Look, Result<Report, String>)>),
    Mapped(usize, Result<Keymap, String>),
    Heard(Heard),
    Sticks(&'static str, Result<Vec<Stick>, String>),
    Saved(Result<String, String>),
    Confirmed(Result<(), String>),
    Restarts(Result<(), String>),
}

pub trait Outside {
    fn does(&mut self, work: Work);
}

pub type Tell = fn(Told);

pub struct Worker {
    tell: Tell,
    talk: Option<Talk>,
    layouts: Sender<(usize, String)>,
}

fn mapped(load: usize, id: &str) -> Told {
    let text = keymap::made(&mut Here::default(), id);
    Told::Mapped(load, text.map(|text| Keymap::parse(&text)))
}

impl Worker {
    pub fn new(tell: Tell) -> Worker {
        let (layouts, asked) = mpsc::channel::<(usize, String)>();
        thread::spawn(move || {
            for (load, id) in asked {
                tell(mapped(load, &id));
            }
        });
        let worker = Worker {
            tell,
            talk: None,
            layouts,
        };
        worker.aside(|| Told::Listed(Box::new(Lists::read())));
        worker
    }

    fn aside(&self, work: impl FnOnce() -> Told + Send + 'static) {
        let tell = self.tell;
        thread::spawn(move || tell(work()));
    }

    fn keyboard(&self, load: usize, id: String) {
        if let Err(lost) = self.layouts.send((load, id)) {
            let words = "The keyboard layout %s can't be loaded: %s";
            let why = t(words, &[&lost.0.1, &lost]);
            (self.tell)(Told::Mapped(load, Err(why)));
        }
    }

    fn install(&mut self, request: &str) {
        let tell = self.tell;
        match Talk::install(request, move |heard| tell(Told::Heard(heard))) {
            Ok(talk) => self.talk = Some(talk),
            Err(why) => tell(Told::Heard(Heard::Ended(None, why))),
        }
    }
}

impl Outside for Worker {
    fn does(&mut self, work: Work) {
        match work {
            Work::Look(look) => self.aside(move || {
                let found = talk::look(&look.wishes);
                Told::Looked(Box::new((look, found)))
            }),
            Work::Keyboard(load, id) => self.keyboard(load, id),
            Work::Install(request) => self.install(&request),
            Work::Stop => {
                if let Some(talk) = &mut self.talk {
                    talk.stop();
                }
            }
            Work::Confirm(asks) => {
                self.aside(move || Told::Confirmed(talk::confirm(&asks)));
            }
            Work::Restart(firmware) => {
                self.aside(move || Told::Restarts(talk::restart(firmware)));
            }
            Work::Sticks(verb, target) => {
                self.aside(move || Told::Sticks(verb, sticks::list(&target)));
            }
            Work::Save(verb, asks) => self.aside(move || Told::Saved(talk::save(verb, &asks))),
        }
    }
}
