use std::cell::RefCell;
use std::rc::Rc;

use solanum_common::look::Mark;
use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::status::Status;

use crate::pane::label;
use crate::sheet::{self, Press, Said};
use crate::view::View;

const GAP: i32 = 12;

pub struct Foot {
    pub root: gtk::Box,
    pub buttons: RefCell<Vec<(Press, gtk::Button)>>,
    row: gtk::Box,
    line: gtk::Box,
    mark: Mark,
    words: gtk::Label,
    said: RefCell<Option<Said>>,
    aside: RefCell<String>,
}

fn pressed(view: &Rc<View>, press: &Press) {
    view.touch(|face| match press {
        Press::Back => face.back(),
        Press::On => face.on(),
        Press::Act(button) if face.over.is_none() => face.act(&button.act),
        Press::Act(_) => {}
    });
}

impl Default for Foot {
    fn default() -> Foot {
        Foot::new()
    }
}

impl Foot {
    pub fn new() -> Foot {
        let foot = Foot {
            root: gtk::Box::new(gtk::Orientation::Vertical, 0),
            buttons: RefCell::default(),
            row: gtk::Box::new(gtk::Orientation::Horizontal, GAP),
            line: gtk::Box::new(gtk::Orientation::Horizontal, GAP),
            mark: Mark::new(Status::NotRun),
            words: label("", "about"),
            said: RefCell::default(),
            aside: RefCell::default(),
        };
        foot.root.add_css_class("foot");
        foot.line.add_css_class("notice");
        foot.row.add_css_class("ends");
        foot.mark.widget().set_valign(gtk::Align::Start);
        foot.words.set_hexpand(true);
        foot.line.append(foot.mark.widget());
        foot.line.append(&foot.words);
        foot.root.append(&foot.line);
        foot.root.append(&foot.row);
        foot
    }

    pub fn build(&self, view: &Rc<View>, foot: &sheet::Foot) {
        while let Some(child) = self.row.first_child() {
            self.row.remove(&child);
        }
        let mut buttons = Vec::new();
        for press in foot.all() {
            let button = gtk::Button::with_label(&press.label());
            let (weak, at) = (Rc::downgrade(view), buttons.len());
            button.connect_clicked(move |_| {
                if let Some(view) = weak.upgrade() {
                    let press = view.foot.press(at);
                    press.iter().for_each(|press| pressed(&view, press));
                }
            });
            buttons.push((press.clone(), button));
        }
        let between = gtk::Box::builder().hexpand(true).build();
        for (at, (_, button)) in buttons.iter().enumerate() {
            if at == foot.left.len() {
                self.row.append(&between);
            }
            self.row.append(button);
        }
        self.buttons.replace(buttons);
    }

    fn press(&self, at: usize) -> Option<Press> {
        let buttons = self.buttons.borrow();
        buttons.get(at).map(|(press, _)| press.clone())
    }

    pub fn update(&self, foot: &sheet::Foot) {
        let now = foot.all().cloned();
        let there: Vec<gtk::Button> = {
            let mut buttons = self.buttons.borrow_mut();
            let shown = buttons.iter_mut().zip(now);
            shown
                .map(|((was, button), press)| {
                    *was = press;
                    button.clone()
                })
                .collect()
        };
        if let Some(last) = there.last() {
            match foot.main {
                true => last.add_css_class("main"),
                false => last.remove_css_class("main"),
            }
        }
        for (button, press) in there.iter().zip(foot.all()) {
            let help = press.help();
            button.set_sensitive(press.on());
            button.set_tooltip_text((!press.on()).then_some(help.as_str()));
            button.update_property(&[Property::Description(&help)]);
        }
    }

    pub fn say(&self, said: Option<&Said>) {
        self.said.replace(said.cloned());
        self.show();
    }

    pub fn aside(&self, help: String) {
        self.aside.replace(help);
        self.show();
    }

    fn show(&self) {
        let said = self.said.borrow().clone();
        let there = said.is_some();
        let aside = self.aside.borrow().clone();
        let (status, words) = said.unwrap_or((Status::NotRun, aside));
        if self.mark.status() != status {
            self.mark.set(status);
        }
        self.mark.widget().set_visible(there);
        self.words.set_text(&words);
        self.line.set_visible(!words.is_empty());
    }

    pub fn main(&self) -> Option<gtk::Button> {
        let buttons = self.buttons.borrow();
        let last = buttons.last().map(|(_, button)| button.clone());
        last.filter(|button| button.has_css_class("main") && button.is_sensitive())
    }

    pub fn order(&self) -> Vec<gtk::Button> {
        let buttons = self.buttons.borrow();
        let on = buttons.iter().rev().map(|(_, button)| button);
        on.filter(|button| button.is_sensitive()).cloned().collect()
    }
}
