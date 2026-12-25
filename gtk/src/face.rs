use std::path::PathBuf;

use os_core::answers::Field;
use os_core::choices::Choice;
use os_core::confirm::Confirm;
use os_core::desk::{Desk, Lists, Page, Question, Then, Wrong};
use os_core::disks::Stick;
use os_core::kept::Kept;
use os_core::rows::Act;
use os_core::session::AGAIN;
use os_core::sticks::Save;
use os_core::talk::Heard;
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::group;
use crate::sheet::{Id, Leaf, Sheet};
use crate::work::{Outside, Told, Work};

const KEY: &str = "save-key";
const LOG: &str = "save-log";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Over {
    Ask(Question),
    Pick(Field, String),
    Sticks(&'static str, Vec<Stick>),
    Log,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    First,
    On(Id),
    After(Id),
    Next,
    Group(usize),
}

pub struct Face {
    pub desk: Desk,
    pub leaf: Leaf,
    pub fault: Option<Wrong>,
    pub over: Option<Over>,
    pub aim: Option<Aim>,
    pub ends: Option<u8>,
    outside: Box<dyn Outside>,
    place: Option<PathBuf>,
    layout: String,
    kept: Kept,
    waits: bool,
}

impl Face {
    pub fn new(desk: Desk, place: Option<PathBuf>, outside: Box<dyn Outside>) -> Face {
        let layout = desk.wishes().keyboard.clone();
        let mut face = Face {
            leaf: Leaf::First,
            fault: None,
            over: None,
            aim: None,
            ends: None,
            outside,
            place,
            layout: layout.clone(),
            kept: Kept::of(&desk),
            waits: false,
            desk,
        };
        face.load(layout);
        face.go(Then::Look);
        face.arrive();
        face
    }

    pub fn sheet(&self) -> Sheet {
        Sheet::of(&self.desk, self.leaf, self.fault.as_ref())
    }

    pub fn leaves(&self) -> bool {
        self.place.is_none()
    }

    fn say(&mut self, status: Status, words: &str) {
        self.desk.note = Some((status, t(words, &[])));
    }

    fn arrive(&mut self) {
        let fault = self.fault.as_ref().and_then(|wrong| wrong.field);
        self.aim = Some(match (fault, self.desk.page, self.leaf) {
            (Some(field), _, _) => Aim::On(Id::Field(field)),
            (None, Page::Review, Leaf::First) => Aim::Next,
            (None, Page::Installing, _) => Aim::On(Id::Group(0)),
            _ => Aim::First,
        });
    }

    pub fn starts_again(&mut self) {
        if self.desk.page == Page::Welcome {
            self.aim = Some(Aim::After(Id::Field(Field::Keyboard)));
        }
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
            Then::Stay | Then::ShowCode => {}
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
            Then::SaveKey => self.sticks(KEY),
            Then::SaveLog => self.sticks(LOG),
        }
    }

    fn restart(&mut self, firmware: bool) {
        self.say(Status::Running, "The computer restarts");
        self.outside.does(Work::Restart(firmware));
    }

    fn sticks(&mut self, verb: &'static str) {
        self.say(Status::Running, "Looking for USB sticks");
        let target = self.desk.wishes().disk.clone();
        self.outside.does(Work::Sticks(verb, target));
    }

    fn pick_stick(&mut self, verb: &'static str, found: Vec<Stick>) {
        if found.is_empty() {
            let words = "Put in a USB stick other than the installer's, then choose it again. It has to be formatted, as FAT or exFAT for example, and one that holds an ISO doesn't count. A stick with no serial number isn't offered, since it can't be told from another";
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
            self.leaf = Leaf::First;
            self.arrive();
        }
        self.keep();
    }

    fn blames(&mut self) {
        let said = self.desk.note.as_ref().map(|(_, words)| words.clone());
        let wrong = self.desk.wrong(self.desk.page);
        let wrong = wrong.filter(|wrong| Some(&wrong.words) == said.as_ref());
        let there = |field: Field| {
            let sheet = self.sheet();
            sheet.body.iter().any(|(id, _)| *id == Id::Field(field))
        };
        if let Some(wrong) = wrong.filter(|wrong| wrong.field.is_some_and(there)) {
            self.desk.note = None;
            self.fault = Some(wrong);
            self.arrive();
        }
    }

    pub fn act(&mut self, act: &Act) {
        let page = self.desk.page;
        self.fault = None;
        self.waits = *act == Act::Next && self.desk.looking;
        if self.waits {
            return;
        }
        let then = self.desk.act(act);
        self.go(then);
        if matches!(act, Act::Pick(_)) {
            self.aim = Some(Aim::Next);
        }
        self.settled(page);
        self.blames();
    }

    pub fn set(&mut self, field: Field, value: &str) {
        let page = self.desk.page;
        self.fault = None;
        self.waits = false;
        let then = self.desk.set(field, value);
        self.go(then);
        if field == Field::Typed && self.desk.wrong(Page::Review).is_none() {
            let words = "That's the disk. The button below erases it and installs";
            self.say(Status::Pass, words);
        }
        self.settled(page);
    }

    pub fn entered(&mut self, field: Field) {
        if field != Field::Typed {
            self.aim = Some(Aim::After(Id::Field(field)));
        } else if let Some(wrong) = self.desk.wrong(Page::Review) {
            self.desk.note = Some((Status::Warn, wrong.words));
        }
    }

    pub fn open(&mut self, field: Field, typed: &str) {
        if self.desk.choices(field).is_empty() {
            return self.say(
                Status::Running,
                "The list is still being read. Try again in a moment",
            );
        }
        self.desk.note = None;
        self.over = Some(Over::Pick(field, typed.to_string()));
    }

    pub fn on(&mut self) {
        let page = self.desk.page;
        self.waits = page == Page::Review && self.desk.looking;
        if page != Page::Review || self.waits {
            return;
        }
        self.desk.note = None;
        match self.desk.stray() {
            Some(then) => self.go(then),
            None => {
                self.leaf = Leaf::Erase;
                self.arrive();
            }
        }
        self.settled(page);
        self.blames();
    }

    fn goes_on(&mut self) {
        if self.desk.looking || !std::mem::take(&mut self.waits) {
            return;
        }
        match self.desk.page {
            Page::Review => self.on(),
            _ => self.act(&Act::Next),
        }
    }

    pub fn back(&mut self) {
        let page = self.desk.page;
        self.fault = None;
        self.waits = false;
        match page {
            Page::Installing if !self.desk.progress.stopping => self.act(&Act::Stop),
            Page::Welcome if self.leaves() && !self.desk.reviewing => self.ends = Some(0),
            Page::Welcome if !self.desk.reviewing => {}
            Page::Installing | Page::Done | Page::Stopped => {}
            Page::Review if self.leaf == Leaf::Erase => self.first_leaf(),
            _ => {
                let then = self.desk.go_back();
                self.go(then);
                self.settled(page);
            }
        }
    }

    fn first_leaf(&mut self) {
        self.desk.set(Field::Typed, "");
        self.leaf = Leaf::First;
        self.arrive();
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
            Some(Over::Pick(field, _)) => {
                self.set(field, id);
                self.aim = Some(Aim::After(Id::Field(field)));
            }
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
        self.blames();
    }

    pub fn listed(&mut self, lists: Lists) {
        self.desk.lists = lists;
    }

    fn walks(&mut self, group: usize) {
        self.aim = match self.aim.take() {
            None | Some(Aim::Group(_)) => Some(Aim::Group(group)),
            Some(Aim::On(Id::Group(_))) => Some(Aim::On(Id::Group(group))),
            aim => aim,
        };
    }

    pub fn told(&mut self, told: Told) {
        let page = self.desk.page;
        let group = group::at(&self.desk.progress);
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
            Told::Saved(saved) => {
                let safe = saved.is_ok() && page == Page::Done && self.desk.back.is_empty();
                self.desk.put_away(saved);
                self.aim = self.aim.take().or(safe.then_some(Aim::Next));
            }
            Told::Confirmed(told) => {
                let then = self.desk.confirmed(told);
                self.go(then);
            }
            Told::Restarts(Ok(())) => {}
            Told::Sticks(_, Err(why)) | Told::Restarts(Err(why)) => {
                self.desk.note = Some((Status::Fail, why));
            }
        }
        let now = group::at(&self.desk.progress);
        if now != group {
            self.walks(now);
        }
        self.settled(page);
        let report = self.desk.report.as_ref();
        let gone = report.is_none_or(|report| report.erases.is_none());
        if self.leaf == Leaf::Erase && gone && !self.desk.looking {
            self.first_leaf();
        }
        self.goes_on();
    }
}
