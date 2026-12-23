use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use os_core::burst::{self, Frame, Rows, SIDE};
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gdk, glib};
use solanum_common::theme::{Colour, Theme};

use crate::canvas::Canvas;
use crate::ink::Ink;

const DOTS: [i32; 5] = [16, 8, 4, 2, 1];
const WHOLE: i32 = SIDE as i32 + 2 * 4;
const TICK: Duration = Duration::from_nanos(16_666_667);
const ROUNDS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inks {
    ground: Colour,
    edge: Colour,
    mark: Colour,
}

impl Inks {
    pub fn of(theme: &Theme) -> Inks {
        Inks {
            ground: theme.colour("bg"),
            edge: theme.colour("line"),
            mark: theme.colour("accent"),
        }
    }
}

pub struct Art {
    pub canvas: Canvas,
    framed: bool,
    rows: Cell<Rows>,
    inks: Cell<Option<Inks>>,
    waits: RefCell<Option<glib::SourceId>>,
}

fn dot(canvas: &Canvas) -> i32 {
    let room = canvas.width().min(canvas.height());
    let fits = DOTS.into_iter().find(|dot| dot * WHOLE <= room);
    fits.unwrap_or(0)
}

fn moves() -> bool {
    gtk::Settings::default().is_none_or(|settings| settings.is_gtk_enable_animations())
}

fn rgba(Colour { r, g, b }: Colour) -> gdk::RGBA {
    let [r, g, b] = [r, g, b].map(|part| f32::from(part) / 255.0);
    gdk::RGBA::new(r, g, b, 1.0)
}

fn follow_scale(canvas: &Canvas) {
    let surface = canvas.native().and_then(|native| native.surface());
    let canvas = canvas.downgrade();
    if let Some(surface) = surface {
        surface.connect_scale_notify(move |_| {
            canvas.upgrade().iter().for_each(Canvas::queue_draw);
        });
    }
}

impl Art {
    fn build(side: i32, framed: bool, rows: Rows, inks: Option<Inks>) -> Rc<Art> {
        let art = Rc::new(Art {
            canvas: Canvas::new(side),
            framed,
            rows: Cell::new(rows),
            inks: Cell::new(inks),
            waits: RefCell::default(),
        });
        let shown = Rc::downgrade(&art);
        art.canvas.draws(move |snapshot| {
            shown.upgrade().iter().for_each(|art| art.draw(snapshot));
        });
        art.canvas.connect_realize(follow_scale);
        art
    }

    pub fn stage(rows: Rows) -> Rc<Art> {
        Art::build(0, false, rows, None)
    }

    pub fn tile(rows: Rows, inks: Inks) -> Rc<Art> {
        let art = Art::build(WHOLE, true, rows, Some(inks));
        art.canvas.set_valign(gtk::Align::Center);
        art
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let ink = Ink::over(&self.canvas, snapshot);
        let inks = self.inks.get();
        if let Some(inks) = inks {
            ink.flood(&rgba(inks.ground));
        }
        if let Some(inks) = inks.filter(|_| self.framed) {
            ink.edge(&rgba(inks.edge));
        }
        let mark = inks.map_or_else(|| self.canvas.color(), |inks| rgba(inks.mark));
        let dot = dot(&self.canvas);
        if dot > 0 {
            ink.picture(&mark, &self.rows.get(), dot);
        }
    }

    pub fn show(&self, rows: Rows, inks: Option<Inks>) {
        self.rest();
        self.rows.set(rows);
        self.inks.set(inks);
        self.canvas.queue_draw();
    }

    fn rest(&self) {
        if let Some(waits) = self.waits.take() {
            waits.remove();
        }
    }

    pub fn play(self: &Rc<Self>) {
        let frames: Rc<[Frame]> = burst::frames().into();
        let from = frames.iter().position(|frame| frame.mark);
        if let Some(from) = from.filter(|_| moves()) {
            self.rest();
            self.step(frames, from, 0);
        }
    }

    fn step(self: &Rc<Self>, frames: Rc<[Frame]>, from: usize, shown: usize) {
        let frame = &frames[(from + shown) % frames.len()];
        self.rows.set(frame.rows);
        self.canvas.queue_draw();
        if shown == ROUNDS * frames.len() {
            return;
        }
        let (art, hold) = (Rc::downgrade(self), TICK * frame.ticks);
        let waits = glib::timeout_add_local_once(hold, move || {
            if let Some(art) = art.upgrade() {
                art.waits.take();
                art.step(frames, from, shown + 1);
            }
        });
        self.waits.replace(Some(waits));
    }
}
