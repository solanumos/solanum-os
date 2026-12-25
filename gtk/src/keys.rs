use std::rc::Weak;

use solanum_common::look::Hints;
use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::access::Wants;
use crate::pane::label;
use crate::view::View;

const GAP: i32 = 16;
const NEAR: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aid {
    Reader,
    Large,
    Keys,
}

pub struct Keys {
    pub root: gtk::Box,
    own: Hints,
    end: Hints,
    aids: Vec<(Aid, gtk::Button)>,
}

impl Aid {
    pub const ALL: [Aid; 3] = [Aid::Reader, Aid::Large, Aid::Keys];

    fn key(self) -> &'static str {
        match self {
            Aid::Reader => "F2",
            Aid::Large => "F3",
            Aid::Keys => "F4",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Aid::Reader => "screen reader",
            Aid::Large => "larger text",
            Aid::Keys => "on-screen keyboard",
        }
    }

    fn on(self, wants: Wants) -> bool {
        match self {
            Aid::Reader => wants.reader,
            Aid::Large => wants.large,
            Aid::Keys => wants.keys,
        }
    }
}

fn pairs<'a>(all: &'a [(&'static str, String)]) -> Vec<(&'a str, &'a str)> {
    all.iter()
        .map(|(keys, word)| (*keys, word.as_str()))
        .collect()
}

impl Keys {
    pub fn new(view: Weak<View>) -> Keys {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("hints");
        let own = Hints::new();
        own.widget().set_hexpand(true);
        root.append(own.widget());
        let aid = |aid: Aid| {
            let pair = gtk::Box::new(gtk::Orientation::Horizontal, NEAR);
            for (text, class) in [(aid.key(), "key"), (aid.word(), "hint")] {
                let word = label(&t(text, &[]), class);
                word.set_wrap(false);
                pair.append(&word);
            }
            let button = gtk::Button::builder().child(&pair).focusable(false).build();
            button.add_css_class("aid");
            button.set_valign(gtk::Align::Center);
            button.set_margin_start(GAP);
            let name = format!("{} {}", aid.key(), t(aid.word(), &[]));
            button.update_property(&[Property::Label(&name)]);
            let view = view.clone();
            button.connect_clicked(move |_| {
                if let Some(view) = view.upgrade() {
                    view.ease(aid);
                }
            });
            root.append(&button);
            (aid, button)
        };
        let aids = Aid::ALL.map(aid).into();
        let end = Hints::new();
        root.append(end.widget());
        Keys {
            root,
            own,
            end,
            aids,
        }
    }

    pub fn tell(&self, own: &[(&'static str, String)], always: &[(&'static str, String)]) {
        self.own.tell(&pairs(own), &[]);
        self.end.tell(&[], &pairs(always));
        self.end.widget().set_visible(!always.is_empty());
    }

    pub fn mark(&self, wants: Wants) {
        for (aid, button) in &self.aids {
            match aid.on(wants) {
                true => button.add_css_class("on"),
                false => button.remove_css_class("on"),
            }
        }
    }
}
