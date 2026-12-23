use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use os_core::burst::{self, Frame, SIDE};
use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{cairo, glib};

const TICKS: u32 = 60;

struct Book {
    frames: Vec<Frame>,
    still: usize,
    at: Cell<usize>,
    waits: RefCell<Option<glib::SourceId>>,
}

pub struct Logo {
    pub area: gtk::DrawingArea,
    book: Rc<Book>,
}

fn paint(cr: &cairo::Context, frame: &Frame, size: i32) {
    let unit = (size / SIDE as i32).max(1);
    for (y, row) in frame.rows.iter().enumerate() {
        for x in (0..SIDE).filter(|x| (row >> (SIDE - 1 - x)) & 1 == 1) {
            let at = |place: usize| f64::from(place as i32 * unit);
            cr.rectangle(at(x), at(y), f64::from(unit), f64::from(unit));
        }
    }
    cr.fill().ok();
}

impl Logo {
    pub fn new(side: i32) -> Logo {
        let area: gtk::DrawingArea = glib::Object::builder()
            .property("accessible-role", gtk::AccessibleRole::Presentation)
            .build();
        area.set_halign(gtk::Align::Start);
        area.set_valign(gtk::Align::End);
        let frames = burst::frames();
        let still = frames.iter().position(|frame| frame.mark).unwrap_or(0);
        let book = Rc::new(Book {
            frames,
            still,
            at: Cell::new(still),
            waits: RefCell::default(),
        });
        let shown = book.clone();
        area.set_draw_func(move |area, cr, width, height| {
            let colour = area.color();
            let [red, green, blue] = [colour.red(), colour.green(), colour.blue()].map(f64::from);
            cr.set_source_rgb(red, green, blue);
            if let Some(frame) = shown.frames.get(shown.at.get()) {
                paint(cr, frame, width.min(height));
            }
        });
        let logo = Logo { area, book };
        logo.size(side);
        logo
    }

    pub fn size(&self, side: i32) {
        self.area.set_content_width(side);
        self.area.set_content_height(side);
    }

    pub fn moves(&self, wanted: bool) {
        let may = gtk::Settings::default().is_none_or(|all| all.is_gtk_enable_animations());
        let moving = self.book.waits.borrow().is_some();
        let wanted = wanted && may && self.area.is_visible();
        if wanted && !moving {
            turn(&self.area, &self.book);
        } else if !wanted && moving {
            if let Some(waits) = self.book.waits.take() {
                waits.remove();
            }
            self.book.at.set(self.book.still);
            self.area.queue_draw();
        }
    }
}

fn turn(area: &gtk::DrawingArea, book: &Rc<Book>) {
    let ticks = book
        .frames
        .get(book.at.get())
        .map_or(TICKS, |frame| frame.ticks);
    let wait = Duration::from_secs(1) * ticks / TICKS;
    let (weak, next) = (area.downgrade(), book.clone());
    let id = glib::timeout_add_local_once(wait, move || {
        next.waits.take();
        if let Some(area) = weak.upgrade() {
            next.at.set((next.at.get() + 1) % next.frames.len().max(1));
            area.queue_draw();
            turn(&area, &next);
        }
    });
    book.waits.replace(Some(id));
}
