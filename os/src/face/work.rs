use std::sync::mpsc::{self, Sender};
use std::thread;

use os_core::confirm::Confirm;
use os_core::desk::Look;
use os_core::disks::Stick;
use os_core::here::Here;
use os_core::keymap::{self, Keymap};
use os_core::report::Report;
use os_core::sticks::{self, Save};
use os_core::talk::{self, Heard, Talk};
use solanum_common::words::t;

use super::screen::Bell;
use super::text::console;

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
    Looked(Box<(Look, Result<Report, String>)>),
    Mapped(usize, Result<Keymap, String>, Option<String>),
    Heard(Heard),
    Sticks(&'static str, Result<Vec<Stick>, String>),
    Saved(Result<String, String>),
    Confirmed(Result<(), String>),
    Restarts(Result<(), String>),
}

pub trait Outside {
    fn does(&mut self, work: Work);
}

#[derive(Clone)]
pub struct Teller {
    pub to: Sender<Told>,
    pub bell: Bell,
}

pub struct Worker {
    teller: Teller,
    talk: Option<Talk>,
    layouts: Sender<(usize, String)>,
}

impl Teller {
    fn tell(&self, told: Told) {
        if self.to.send(told).is_ok() {
            self.bell.ring();
        }
    }
}

fn mapped(load: usize, id: &str) -> Told {
    let text = keymap::made(&mut Here::default(), id);
    let loaded = match &text {
        Ok(text) if console() => keymap::load(text).err(),
        _ => None,
    };
    let keymap = text.map(|text| Keymap::parse(&text));
    Told::Mapped(load, keymap, loaded)
}

impl Worker {
    pub fn new(teller: Teller) -> Worker {
        let (layouts, asked) = mpsc::channel::<(usize, String)>();
        let loader = teller.clone();
        thread::spawn(move || {
            for (load, id) in asked {
                loader.tell(mapped(load, &id));
            }
        });
        Worker {
            teller,
            talk: None,
            layouts,
        }
    }

    fn aside(&self, work: impl FnOnce() -> Told + Send + 'static) {
        let teller = self.teller.clone();
        thread::spawn(move || teller.tell(work()));
    }

    fn install(&mut self, request: &str) {
        let teller = self.teller.clone();
        let tell = move |heard| teller.tell(Told::Heard(heard));
        match Talk::install(request, tell) {
            Ok(talk) => self.talk = Some(talk),
            Err(why) => self.teller.tell(Told::Heard(Heard::Ended(None, why))),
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
            Work::Keyboard(load, id) => {
                if let Err(lost) = self.layouts.send((load, id)) {
                    let why = t(
                        "The keyboard layout %s can't be loaded: %s",
                        &[&lost.0.1, &lost],
                    );
                    self.teller.tell(Told::Mapped(load, Err(why), None));
                }
            }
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
