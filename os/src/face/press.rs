use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use os_core::answers::Field;
use os_core::desk::{Page, YES};
use os_core::rows::{Act, Entry, Kind, Row};
use solanum_common::status::Status;
use solanum_common::words::t;

use super::Face;
use super::over::{Over, Picked, Picker, What};

const FAR: isize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Field(Field),
    Act(Act, String),
}

pub fn control(key: &KeyEvent, letter: char) -> bool {
    key.code == KeyCode::Char(letter) && key.modifiers.contains(KeyModifiers::CONTROL)
}

pub fn rubs(key: &KeyEvent) -> bool {
    key.code == KeyCode::Backspace || control(key, 'h')
}

pub fn clears(key: &KeyEvent) -> bool {
    control(key, 'u')
}

pub fn typed(key: &KeyEvent) -> Option<char> {
    let held = KeyModifiers::CONTROL | KeyModifiers::ALT;
    match key.code {
        KeyCode::Char(letter) if !letter.is_control() && !key.modifiers.intersects(held) => {
            Some(letter)
        }
        _ => None,
    }
}

impl Face {
    fn row(&self) -> Option<Row> {
        let rows = self.desk.rows().into_iter();
        rows.filter(Row::takes_keys).nth(self.place.at)
    }

    fn ids(&self) -> Vec<Id> {
        let id = |row: Row| match row {
            Row::Entry(entry) => Some(Id::Field(entry.field)),
            Row::Button(button) => Some(Id::Act(button.act, button.label)),
            _ => None,
        };
        self.desk.rows().into_iter().filter_map(id).collect()
    }

    pub fn settle(&mut self) {
        let ids = self.ids();
        let held = |held: &Id| ids.iter().position(|id| id == held);
        match self.held.as_ref().and_then(held) {
            Some(at) => self.place.at = at,
            None => self.arrive(),
        }
    }

    fn hold(&mut self, at: usize) {
        self.place.at = at;
        self.place.scrolled = false;
        self.held = self.ids().into_iter().nth(at);
    }

    pub fn arrive(&mut self) {
        let wanted = self.desk.begins_on().map(Id::Field);
        let found = self.ids().into_iter().position(|id| Some(id) == wanted);
        self.hold(found.unwrap_or(0));
    }

    pub fn reach(&mut self, act: &Act) {
        let found = |id: Id| matches!(id, Id::Act(each, _) if each == *act);
        if let Some(at) = self.ids().into_iter().position(found) {
            self.hold(at);
        }
    }

    fn walk(&mut self, by: isize) {
        let last = self.ids().len().saturating_sub(1);
        self.hold(self.place.at.saturating_add_signed(by).min(last));
    }

    fn scroll(&mut self, by: isize) {
        self.place.scrolled = true;
        self.place.top = self.place.top.saturating_add_signed(by);
    }

    pub fn press(&mut self, key: &KeyEvent) {
        if self.over.is_some() {
            return self.press_over(key);
        }
        match key.code {
            KeyCode::Up | KeyCode::BackTab => return self.walk(-1),
            KeyCode::Down | KeyCode::Tab => return self.walk(1),
            KeyCode::PageUp => return self.scroll(-FAR),
            KeyCode::PageDown => return self.scroll(FAR),
            KeyCode::Esc => return self.leave(),
            _ => {}
        }
        match self.row() {
            Some(Row::Entry(entry)) => self.press_entry(&entry, key),
            Some(Row::Button(button)) => {
                if matches!(key.code, KeyCode::Enter | KeyCode::Char(' ')) {
                    self.act(&button.act);
                }
            }
            _ => {}
        }
    }

    fn leave(&mut self) {
        match self.desk.page {
            Page::Installing if !self.desk.progress.stopping => self.act(&Act::Stop),
            Page::Welcome if self.place.leaves && !self.desk.reviewing => self.left = true,
            Page::Welcome if !self.desk.reviewing => {}
            Page::Installing | Page::Done | Page::Stopped => {}
            _ => {
                let then = self.desk.go_back();
                self.arrive();
                self.go(then);
            }
        }
    }

    fn press_entry(&mut self, entry: &Entry, key: &KeyEvent) {
        let presses = matches!(key.code, KeyCode::Enter | KeyCode::Char(' '));
        match entry.kind {
            Kind::Pick => match typed(key).filter(|letter| *letter != ' ') {
                Some(letter) => self.pick(entry, Some(letter)),
                None if presses => self.pick(entry, None),
                None => {}
            },
            Kind::Switch if presses => {
                let next = if self.desk.is_on(entry.field) {
                    ""
                } else {
                    YES
                };
                self.set(entry.field, next);
            }
            Kind::Switch => {}
            Kind::Text | Kind::Secret => self.write(entry.field, key),
        }
    }

    fn pick(&mut self, entry: &Entry, letter: Option<char>) {
        let items = self.desk.choices(entry.field).to_vec();
        let now = self.desk.typed_in(entry.field);
        let what = What::Field(entry.field);
        let mut picker = Picker::new(what, &entry.label, items, now);
        if let Some(letter) = letter {
            picker.write(letter);
        }
        self.over = Some(Over::Picker(picker));
    }

    fn write(&mut self, field: Field, key: &KeyEvent) {
        let mut text = self.desk.typed_in(field).to_string();
        match key.code {
            KeyCode::Enter if field == Field::Typed => {
                let words = "That's the disk. The line below erases it and installs";
                let wrong = self.desk.wrong(Page::Review);
                self.desk.note = Some(match wrong {
                    Some(wrong) => (Status::Warn, wrong.words),
                    None => (Status::Pass, t(words, &[])),
                });
                return;
            }
            KeyCode::Enter => return self.walk(1),
            _ if clears(key) => text.clear(),
            _ if rubs(key) => {
                text.pop();
            }
            _ => match typed(key) {
                Some(letter) => text.push(letter),
                None => return,
            },
        }
        self.set(field, &text);
    }

    fn press_over(&mut self, key: &KeyEvent) {
        let Some(mut over) = self.over.take() else {
            return;
        };
        let picked = match over.press(key) {
            Picked::Nothing => {
                self.over = Some(over);
                return;
            }
            Picked::Back => return,
            Picked::Item(at) => at,
        };
        match over {
            Over::Picker(picker) => {
                let Some(id) = picker.id(picked) else {
                    return;
                };
                match picker.what {
                    What::Field(field) => {
                        self.set(field, &id);
                        self.walk(1);
                    }
                    What::Stick(verb, sticks) => self.save(verb, &id, &sticks),
                }
            }
            Over::Ask(ask) if picked == 0 => self.desk.declined(ask.question),
            Over::Ask(ask) => {
                let then = self.desk.agreed(ask.question);
                self.go(then);
            }
            Over::View(_) => {}
        }
    }
}
