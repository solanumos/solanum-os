use std::rc::Rc;

use os_core::choices::Choice;
use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, glib};
use solanum_common::look::{Frame, Row};
use solanum_common::words::t;

use crate::line::{field_in, letter, typing};
use crate::over::Sub;

pub struct Asked<'a> {
    pub title: &'a str,
    pub items: Vec<Choice>,
    pub now: &'a str,
    pub typed: &'a str,
}

pub fn picker(parent: &gtk::Window, asked: Asked, picked: impl Fn(&str) + 'static) -> Sub {
    let sub = Sub::new(parent, asked.title);
    if let Some(search) =
        field_in(sub.frame.widget().upcast_ref()).and_downcast::<gtk::SearchEntry>()
    {
        search.set_search_delay(0);
    }
    let picked = Rc::new(picked);
    let mut chosen = None;
    for item in asked.items {
        let row = Row::button(&item.label, "").keywords(&[&item.id]);
        let now = item.id == asked.now;
        let row = match now {
            true => row.tag(&t("Picked", &[])),
            false => row,
        };
        let tell = picked.clone();
        let row = row.on_change(move |_| tell(&item.id));
        chosen = chosen.or(now.then(|| row.clone()));
        sub.page.add(&row);
    }
    match chosen {
        _ if !asked.typed.is_empty() => sub.frame.search(asked.typed),
        Some(row) => sub.frame.go(&row),
        None => {}
    }
    at_once(&sub);
    sub
}

pub fn find(frame: &Frame, more: &str) {
    if let Some(search) = field_in(frame.widget().upcast_ref()) {
        frame.search(&format!("{}{more}", search.text()));
    }
}

fn at_once(sub: &Sub) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (weak, frame) = (sub.window.downgrade(), sub.frame.clone());
    keys.connect_key_pressed(move |_, key, _, held| {
        let Some(window) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let entering = matches!(
            key,
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
        );
        let there = window.is_active();
        let focus = gtk::prelude::GtkWindowExt::focus(&window);
        if there && typing(focus.as_ref()) {
            return glib::Propagation::Proceed;
        }
        match letter(key, held) {
            Some(letter) => find(&frame, &letter.to_string()),
            None => return glib::Propagation::from(entering && !there),
        }
        glib::Propagation::Stop
    });
    sub.window.add_controller(keys);
}
