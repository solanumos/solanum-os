use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, glib};
use solanum_common::words::t;

use crate::column::grown;
use crate::log::Log;
use crate::pane::label;

const EDGES: i32 = 64;
const LIST: (i32, i32) = (480, 560);
const LOG: (i32, i32) = (960, 640);

fn sized(parent: &gtk::Window, title: &str, (wide, high): (i32, i32)) -> gtk::Window {
    let window: gtk::Window = glib::Object::builder()
        .property("accessible-role", gtk::AccessibleRole::Dialog)
        .property("transient-for", parent)
        .property("modal", true)
        .property("title", title)
        .build();
    window.add_css_class("dialog");
    let fits = |size: i32, room: i32| match room > EDGES {
        true => grown(size).min(room - EDGES),
        false => grown(size),
    };
    let (wide, high) = (fits(wide, parent.width()), fits(high, parent.height()));
    window.set_default_size(wide, high);
    window
}

pub fn window(parent: &gtk::Window, title: &str) -> gtk::Window {
    sized(parent, title, LIST)
}

pub fn back(window: &gtk::Window) -> gtk::Box {
    let back = gtk::Button::with_label(&t("Go back", &[]));
    let weak = window.downgrade();
    back.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    buttons.add_css_class("buttons");
    buttons.set_halign(gtk::Align::End);
    buttons.append(&back);
    buttons
}

pub fn log(parent: &gtk::Window) -> (gtk::Window, Log) {
    let title = t("The log", &[]);
    let (window, log) = (sized(parent, &title, LOG), Log::new());
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.append(&label(&title, "question"));
    log.root.add_css_class("field");
    column.append(&log.root);
    column.append(&back(&window));
    window.set_child(Some(&column));
    let keys = gtk::EventControllerKey::new();
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        let leaving = key == gdk::Key::Escape;
        if let Some(window) = weak.upgrade().filter(|_| leaving) {
            window.close();
        }
        glib::Propagation::from(leaving)
    });
    window.add_controller(keys);
    (window, log)
}
