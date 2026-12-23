use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use os_core::burst::{self, Frame, Rows, SIDE};
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, glib};

use crate::canvas::Canvas;
use crate::ink::Ink;

const DOTS: [i32; 5] = [16, 8, 4, 2, 1];
const WHOLE: i32 = SIDE as i32 + 2 * 4;
const TICK: Duration = Duration::from_nanos(16_666_667);
const ROUNDS: usize = 2;

pub struct Art {
    pub canvas: Canvas,
    rows: Cell<Rows>,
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
    pub fn new(rows: Rows) -> Rc<Art> {
        let art = Rc::new(Art {
            canvas: Canvas::new(0),
            rows: Cell::new(rows),
            waits: RefCell::default(),
        });
        let shown = Rc::downgrade(&art);
        art.canvas.draws(move |snapshot| {
            shown.upgrade().iter().for_each(|art| art.draw(snapshot));
        });
        art.canvas.connect_realize(follow_scale);
        art
    }

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let ink = Ink::over(&self.canvas, snapshot);
        let dot = dot(&self.canvas);
        if dot > 0 {
            ink.picture(&self.canvas.color(), &self.rows.get(), dot);
        }
    }

    pub fn show(&self, rows: Rows) {
        self.rest();
        self.rows.set(rows);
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
