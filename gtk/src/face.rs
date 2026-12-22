use std::path::PathBuf;

use os_core::answers::Field;
use os_core::choices::Choice;
use os_core::confirm::Confirm;
use os_core::desk::{Desk, Lists, Page, Question, Then};
use os_core::disks::Stick;
use os_core::kept::Kept;
use os_core::rows::Act;
use os_core::session::AGAIN;
use os_core::sticks::Save;
use os_core::talk::Heard;
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::code;
use crate::work::{Outside, Told, Work};

const KEY: &str = "save-key";
const LOG: &str = "save-log";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Over {
    Ask(Question),
    Pick(Field, String),
    Sticks(&'static str, Vec<Stick>),
    Code(Vec<Vec<bool>>),
    Log,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    Begin(Option<Field>),
    Act(Act),
}

pub struct Face {
    pub desk: Desk,
    pub over: Option<Over>,
    pub aim: Option<Aim>,
    pub ends: Option<u8>,
    outside: Box<dyn Outside>,
    place: Option<PathBuf>,
    layout: String,
    kept: Kept,
}

impl Face {
    pub fn new(desk: Desk, place: Option<PathBuf>, outside: Box<dyn Outside>) -> Face {
        let layout = desk.wishes().keyboard.clone();
        let mut face = Face {
            over: None,
            aim: None,
            ends: None,
            outside,
            place,
            layout: layout.clone(),
            kept: Kept::of(&desk),
            desk,
        };
        face.load(layout);
        face.go(Then::Look);
        face.arrive();
        face
    }

    pub fn leaves(&self) -> bool {
        self.place.is_none()
    }

    fn say(&mut self, status: Status, words: &str) {
        self.desk.note = Some((status, t(words, &[])));
    }

    fn arrive(&mut self) {
        self.aim = Some(Aim::Begin(self.desk.begins_on()));
    }

    fn load(&mut self, id: String) {
        let load = self.desk.loads();
        self.outside.does(Work::Keyboard(load, id));
    }

    fn keep(&mut self) {
        let now = Kept::of(&self.desk);
        if now == self.kept {
            return;
        }
        if let Some(Err(error)) = self.place.as_ref().map(|path| now.save(path)) {
            let words = "Your answers aren't kept if this screen closes: %s";
            self.desk.note = Some((Status::Warn, t(words, &[&error])));
        }
        self.kept = now;
    }

    fn keyboard(&mut self, id: String) {
        let Some(place) = self.place.as_ref().filter(|_| id != self.layout) else {
            return self.load(id);
        };
        match Kept::of(&self.desk).save(place) {
            Ok(()) => self.ends = Some(AGAIN),
            Err(error) => {
                let before = self.layout.clone();
                self.desk.set(Field::Keyboard, &before);
                self.load(before);
                let words = "The keyboard stays as it was, since your answers can't be kept: %s";
                self.desk.note = Some((Status::Fail, t(words, &[&error])));
            }
        }
    }

    fn go(&mut self, then: Then) {
        match then {
            Then::Stay => {}
            Then::Look => {
                let look = self.desk.looks();
                self.outside.does(Work::Look(look));
            }
            Then::Keyboard(id) => self.keyboard(id),
            Then::Ask(question) => self.over = Some(Over::Ask(question)),
            Then::Install(request) => self.outside.does(Work::Install(request)),
            Then::Stop => self.outside.does(Work::Stop),
            Then::Confirm => {
                let asks = Confirm::of(&self.desk);
                self.outside.does(Work::Confirm(asks));
            }
            Then::Restart => self.restart(false),
            Then::Firmware => self.restart(true),
            Then::ShowLog => self.over = Some(Over::Log),
            Then::ShowCode => self.code(),
            Then::SaveKey => self.sticks(KEY),
            Then::SaveLog => self.sticks(LOG),
        }
    }

    fn restart(&mut self, firmware: bool) {
        self.say(Status::Running, "The computer restarts");
        self.outside.does(Work::Restart(firmware));
    }

    fn code(&mut self) {
        let code = self.desk.progress.key().and_then(code::squares);
        match code {
            Some(squares) => self.over = Some(Over::Code(squares)),
            None => {
                let words = "The QR code can't be drawn. Write the key down, or save it to a stick";
                self.say(Status::Fail, words);
            }
        }
    }

    fn sticks(&mut self, verb: &'static str) {
        self.say(Status::Running, "Looking for USB sticks");
        let target = self.desk.wishes().disk.clone();
        self.outside.does(Work::Sticks(verb, target));
    }

    fn pick_stick(&mut self, verb: &'static str, found: Vec<Stick>) {
        if found.is_empty() {
            let words = "Put in a USB stick other than the installer's, then choose it again. A stick with no serial number isn't offered, since it can't be told from another";
            return self.say(Status::Warn, words);
        }
        self.desk.note = None;
        self.over = Some(Over::Sticks(verb, found));
    }

    fn save(&mut self, verb: &'static str, stick: &Stick) {
        let key = self.desk.progress.key().filter(|_| verb == KEY);
        let wishes = self.desk.wishes();
        let asks = Save {
            stick: stick.path.clone(),
            id: stick.id.clone(),
            target: wishes.disk.clone(),
            host: wishes.host.clone(),
            key: key.unwrap_or_default().to_string(),
        };
        let words = t("Saving to %s", &[&stick.name]);
        self.desk.note = Some((Status::Running, words));
        self.outside.does(Work::Save(verb, asks));
    }

    fn settled(&mut self, page: Page) {
        if self.desk.page != page {
            self.arrive();
        }
        self.keep();
    }

    pub fn act(&mut self, act: &Act) {
        let page = self.desk.page;
        let then = self.desk.act(act);
        self.go(then);
        if matches!(act, Act::Pick(_)) {
            self.aim = Some(Aim::Act(Act::Next));
        }
        self.settled(page);
    }

    pub fn set(&mut self, field: Field, value: &str) {
        let page = self.desk.page;
        let then = self.desk.set(field, value);
        self.go(then);
        if field == Field::Typed && !value.is_empty() {
            self.named();
        }
        self.settled(page);
    }

    fn named(&mut self) {
        let words = "That's the disk. The button below erases it and installs";
        self.desk.note = Some(match self.desk.wrong(Page::Review) {
            Some(wrong) => (Status::Warn, wrong.words),
            None => (Status::Pass, t(words, &[])),
        });
    }

    pub fn open(&mut self, field: Field, typed: &str) {
        self.over = Some(Over::Pick(field, typed.to_string()));
    }

    pub fn back(&mut self) {
        let page = self.desk.page;
        match page {
            Page::Installing if !self.desk.progress.stopping => self.act(&Act::Stop),
            Page::Welcome if self.leaves() => self.ends = Some(0),
            Page::Installing | Page::Welcome | Page::Done | Page::Stopped => {}
            _ => {
                let then = self.desk.go_back();
                self.go(then);
                self.settled(page);
            }
        }
    }

    pub fn items(&self) -> Vec<Choice> {
        match &self.over {
            Some(Over::Pick(field, _)) => self.desk.choices(*field).to_vec(),
            Some(Over::Sticks(_, found)) => {
                let choice = |stick: &Stick| Choice {
                    id: stick.path.clone(),
                    label: stick.name.clone(),
                };
                found.iter().map(choice).collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn dismissed(&mut self) {
        self.over = None;
    }

    pub fn picked(&mut self, id: &str) {
        match self.over.take() {
            Some(Over::Pick(field, _)) => self.set(field, id),
            Some(Over::Sticks(verb, found)) => {
                if let Some(stick) = found.iter().find(|stick| stick.path == id) {
                    self.save(verb, stick);
                }
            }
            over => self.over = over,
        }
    }

    pub fn answered(&mut self, question: Question, agreed: bool) {
        if self.over != Some(Over::Ask(question)) {
            return;
        }
        self.over = None;
        let page = self.desk.page;
        if agreed {
            let then = self.desk.agreed(question);
            self.go(then);
        } else {
            self.desk.declined(question);
        }
        self.settled(page);
    }

    pub fn listed(&mut self, lists: Lists) {
        self.desk.lists = lists;
    }

    pub fn told(&mut self, told: Told) {
        let page = self.desk.page;
        match told {
            Told::Listed(lists) => self.listed(*lists),
            Told::Looked(looked) => {
                let (look, found) = *looked;
                let then = self.desk.looked(&look, found);
                self.go(then);
            }
            Told::Mapped(load, keymap) => self.desk.mapped(load, keymap),
            Told::Heard(Heard::Said(event)) => self.desk.progress.heard(&event),
            Told::Heard(Heard::Ended(code, errors)) => {
                self.over = None;
                self.desk.ended(code, &errors);
            }
            Told::Sticks(verb, Ok(found)) => self.pick_stick(verb, found),
            Told::Saved(saved) => self.desk.put_away(saved),
            Told::Confirmed(told) => {
                let then = self.desk.confirmed(told);
                self.go(then);
            }
            Told::Restarts(Ok(())) => {}
            Told::Sticks(_, Err(why)) | Told::Restarts(Err(why)) => {
                self.desk.note = Some((Status::Fail, why));
            }
        }
        self.settled(page);
    }
}
