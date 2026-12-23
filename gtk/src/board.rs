use std::cell::Cell;
use std::rc::{Rc, Weak};

use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::view::View;

const GAP: i32 = 6;
const LETTERS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"];
const SIGNS: [&str; 4] = ["1234567890", "!@#$%^&*()", "-_=+[]{};:", "'\",.<>/?\\|"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Letter(char),
    Shift,
    Signs,
    Erase,
    Enter,
}

pub struct Board {
    pub root: gtk::Box,
    rows: gtk::Box,
    state: Rc<State>,
}

struct State {
    shifted: Cell<bool>,
    signs: Cell<bool>,
    view: Weak<View>,
}

fn capped(cap: Cap, text: &str, state: &Rc<State>) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(text)
        .focusable(false)
        .focus_on_click(false)
        .build();
    let weak = Rc::downgrade(state);
    button.connect_clicked(move |_| {
        let view = weak.upgrade().and_then(|state| state.view.upgrade());
        if let Some(view) = view {
            view.board.hit(&view, cap);
        }
    });
    button
}

impl Board {
    pub fn new(view: Weak<View>) -> Board {
        let rows = gtk::Box::new(gtk::Orientation::Vertical, GAP);
        rows.set_halign(gtk::Align::Center);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("board");
        root.append(&rows);
        root.set_visible(false);
        let state = State {
            shifted: Cell::new(false),
            signs: Cell::new(false),
            view,
        };
        let board = Board {
            root,
            rows,
            state: Rc::new(state),
        };
        board.lay();
        board
    }

    pub fn show(&self, wanted: bool) {
        self.root.set_visible(wanted);
    }

    fn line(&self, letters: &str) -> gtk::Box {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        line.set_halign(gtk::Align::Center);
        for letter in letters.chars() {
            let letter = match self.state.shifted.get() {
                true => letter.to_ascii_uppercase(),
                false => letter,
            };
            let cap = capped(Cap::Letter(letter), &letter.to_string(), &self.state);
            cap.add_css_class("cap");
            line.append(&cap);
        }
        line
    }

    fn lay(&self) {
        while let Some(child) = self.rows.first_child() {
            self.rows.remove(&child);
        }
        let signs = self.state.signs.get();
        let letters = if signs { SIGNS } else { LETTERS };
        for each in letters {
            self.rows.append(&self.line(each));
        }
        let last = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        last.set_halign(gtk::Align::Center);
        let other = if signs { "abc" } else { "?123" };
        let caps = [
            (Cap::Shift, "Shift", "two"),
            (Cap::Signs, other, "two"),
            (Cap::Letter(' '), "Space", "four"),
            (Cap::Erase, "Delete", "two"),
            (Cap::Enter, "Enter", "two"),
        ];
        for (cap, word, class) in caps {
            let button = capped(cap, &t(word, &[]), &self.state);
            button.add_css_class(class);
            if cap == Cap::Shift {
                button.set_sensitive(!signs);
                if self.state.shifted.get() {
                    button.add_css_class("on");
                }
            }
            last.append(&button);
        }
        self.rows.append(&last);
        let name = t("On-screen keyboard", &[]);
        self.root.update_property(&[Property::Label(&name)]);
    }

    fn hit(&self, view: &Rc<View>, cap: Cap) {
        let (shifted, signs) = (&self.state.shifted, &self.state.signs);
        match cap {
            Cap::Shift => shifted.set(!shifted.get()),
            Cap::Signs => {
                signs.set(!signs.get());
                shifted.set(false);
            }
            _ => {
                view.capped(cap);
                if !shifted.replace(false) {
                    return;
                }
            }
        }
        self.lay();
    }
}
