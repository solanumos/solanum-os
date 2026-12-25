use std::cell::Cell;
use std::rc::Rc;

use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::chords::{self, CLOSE, Chord};
use crate::sheet::{Hint, Page, Sheet, caption, tick};
use crate::stage::Scene;

const TITLE: &str = "Try a few keys";
const LEAD: &str =
    "Super is the key with the Windows logo, left of Alt.\nEach one you press gets a mark.";
const AGAIN: &str = "The menu opens this window again.";
const CLOSES: &str = "%s closes this window too. The menu opens it again.";
const ALL: &str = "That's all of them. The menu opens this window again.";

struct Line {
    chord: Chord,
    root: gtk::ListBoxRow,
    tried: Cell<bool>,
}

pub struct Keys {
    sheet: Rc<Sheet>,
    list: gtk::ListBox,
    lines: Vec<Line>,
    end: gtk::Label,
}

fn caps(keys: &[String]) -> gtk::Box {
    let caps = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    caps.set_valign(gtk::Align::Center);
    for (at, key) in keys.iter().enumerate() {
        let cap = gtk::Label::new(Some(key));
        cap.add_css_class("key");
        if at + 1 < keys.len() {
            cap.add_css_class("held");
        }
        caps.append(&cap);
    }
    caps
}

impl Line {
    fn new(chord: Chord) -> Line {
        let does = caption(&chord.does, "does");
        does.set_hexpand(true);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        line.append(&tick());
        line.append(&caption(&chord.name, "name"));
        line.append(&does);
        line.append(&caps(&chord.keys));
        let root = gtk::ListBoxRow::new();
        root.set_child(Some(&line));
        root.update_property(&[
            gtk::accessible::Property::Label(&chord.name),
            gtk::accessible::Property::Description(&chord.said()),
        ]);
        Line {
            chord,
            root,
            tried: Cell::new(false),
        }
    }

    fn mark(&self) {
        if self.tried.replace(true) {
            return;
        }
        self.root.add_css_class("done");
        let said = [self.chord.said(), t("Tried", &[])].join(". ");
        self.root
            .update_property(&[gtk::accessible::Property::Description(&said)]);
        let word = t("%s, tried", &[&self.chord.name]);
        self.root
            .announce(&word, gtk::AccessibleAnnouncementPriority::Medium);
    }
}

impl Keys {
    pub fn new() -> Option<Rc<Keys>> {
        let lines: Vec<Line> = chords::matter().into_iter().map(Line::new).collect();
        if lines.is_empty() {
            return None;
        }
        let sheet = Sheet::new(&t(TITLE, &[]), &t(LEAD, &[]));
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::None);
        list.add_css_class("chords");
        list.update_property(&[gtk::accessible::Property::Label(&t("Keys", &[]))]);
        lines.iter().for_each(|line| list.append(&line.root));
        let closes = lines.iter().find(|line| line.chord.runs(CLOSE));
        let end = closes.map_or_else(
            || t(AGAIN, &[]),
            |line| t(CLOSES, &[&line.chord.keys.join("+")]),
        );
        let end = caption(&end, "end");
        sheet.add(&list);
        sheet.add(&end);
        let keys = Rc::new(Keys {
            sheet,
            list,
            lines,
            end,
        });
        let weak = Rc::downgrade(&keys);
        keys.list.connect_row_activated(move |_, row| {
            let keys = weak.upgrade();
            let line = keys.as_ref().and_then(|keys| keys.line(row.upcast_ref()));
            line.iter().for_each(|line| line.chord.run());
        });
        Some(keys)
    }

    fn line(&self, row: &gtk::Widget) -> Option<&Line> {
        self.lines.iter().find(|line| line.root == *row)
    }

    pub fn heard(&self, command: &str) {
        let mut lines = self.lines.iter();
        if let Some(line) = lines.find(|line| line.chord.runs(command)) {
            line.mark();
        }
        if self.lines.iter().all(|line| line.tried.get()) {
            self.end.set_text(&t(ALL, &[]));
        }
    }
}

impl Page for Keys {
    fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    fn scene(&self) -> Scene {
        Scene::Board
    }

    fn stops(&self) -> Vec<gtk::Widget> {
        let first = self.lines.first();
        first
            .map(|line| line.root.clone().upcast())
            .into_iter()
            .collect()
    }

    fn hints(&self, focus: &gtk::Widget) -> Vec<Hint> {
        match self.line(focus) {
            Some(line) => {
                let word = match line.chord.runs(CLOSE) {
                    true => "close this window",
                    false => "run it",
                };
                vec![
                    ("Up Down", t("move", &[])),
                    ("Enter", t(word, &[])),
                    ("Tab", t("buttons", &[])),
                ]
            }
            None => Vec::new(),
        }
    }

    fn list(&self) -> Option<String> {
        Some(t("keys", &[]))
    }
}
