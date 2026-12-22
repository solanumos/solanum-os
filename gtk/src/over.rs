use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, glib};
use solanum_common::look::{Frame, Page};
use solanum_common::words::t;

use crate::line::label;
use crate::log::Log;

const GAP: i32 = 16;
const QUIET: usize = 2;
const UNIT: i32 = 8;
const SIZE: (i32, i32) = (640, 640);

pub struct Sub {
    pub window: gtk::Window,
    pub frame: Frame,
    pub page: Page,
}

pub fn window(parent: &gtk::Window, title: &str) -> gtk::Window {
    let window: gtk::Window = glib::Object::builder()
        .property("accessible-role", gtk::AccessibleRole::Dialog)
        .property("transient-for", parent)
        .property("modal", true)
        .property("title", title)
        .build();
    window.add_css_class("dialog");
    let fits = |size: i32, room: i32| if room > 0 { size.min(room) } else { size };
    let (wide, high) = (parent.width(), parent.height());
    window.set_default_size(fits(SIZE.0, wide), fits(SIZE.1, high));
    window
}

pub fn back(window: &gtk::Window) -> gtk::Button {
    let back = gtk::Button::with_label(&t("Go back", &[]));
    back.set_halign(gtk::Align::End);
    let weak = window.downgrade();
    back.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    back
}

impl Sub {
    pub fn new(parent: &gtk::Window, title: &str) -> Sub {
        let window = window(parent, title);
        let frame = Frame::without_sidebar();
        let page = frame.page("over", title, "");
        window.set_child(Some(frame.widget()));
        Sub {
            window,
            frame,
            page,
        }
    }
}

fn paint(cr: &gtk::cairo::Context, squares: &[Vec<bool>], width: i32, height: i32) {
    let side = squares.len() + 2 * QUIET;
    let room = usize::try_from(width.min(height)).unwrap_or(0);
    let unit = (room / side).max(1);
    let all = (unit * side) as f64;
    let from = |size: i32| ((f64::from(size) - all) / 2.0).max(0.0).floor();
    let (left, top) = (from(width), from(height));
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.rectangle(left, top, all, all);
    cr.fill().ok();
    cr.set_source_rgb(0.0, 0.0, 0.0);
    let at = |place: usize| ((place + QUIET) * unit) as f64;
    for (y, line) in squares.iter().enumerate() {
        for (x, _) in line.iter().enumerate().filter(|(_, dark)| **dark) {
            cr.rectangle(left + at(x), top + at(y), unit as f64, unit as f64);
        }
    }
    cr.fill().ok();
}

pub fn code(squares: Vec<Vec<bool>>) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .accessible_role(gtk::AccessibleRole::Img)
        .build();
    let name = t("Your recovery key as a QR code", &[]);
    area.update_property(&[Property::Label(&name)]);
    let side = i32::try_from(squares.len() + 2 * QUIET).unwrap_or(0) * UNIT;
    area.set_content_width(side);
    area.set_content_height(side);
    area.set_draw_func(move |_, cr, width, height| paint(cr, &squares, width, height));
    area
}

pub fn log(parent: &gtk::Window) -> (gtk::Window, Log) {
    let title = t("The log", &[]);
    let (window, log) = (window(parent, &title), Log::new());
    let column = gtk::Box::new(gtk::Orientation::Vertical, GAP);
    column.append(&label(&title, "question"));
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
