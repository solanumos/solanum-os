use os_core::burst::{Rows, SIDE};
use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, graphene};

use crate::canvas::Canvas;

const NEAR: f64 = 1e-3;

pub struct Ink<'a> {
    snapshot: &'a gtk::Snapshot,
    scale: f64,
    lost: [f64; 2],
    room: [f64; 2],
}

fn place(canvas: &Canvas) -> Option<([f64; 2], f64)> {
    let native = canvas.native()?;
    let scale = native.surface()?.scale();
    let (left, top) = native.surface_transform();
    let here = canvas.compute_point(&native, &graphene::Point::zero())?;
    Some((
        [left + f64::from(here.x()), top + f64::from(here.y())],
        scale,
    ))
}

impl Ink<'_> {
    pub fn over<'a>(canvas: &Canvas, snapshot: &'a gtk::Snapshot) -> Ink<'a> {
        let (at, scale) = place(canvas).unwrap_or(([0.0, 0.0], 1.0));
        let lost = at.map(|at| (at * scale - NEAR).ceil() - at * scale);
        let room = |size: i32, lost: f64| (f64::from(size) * scale - lost + NEAR).floor();
        Ink {
            snapshot,
            scale,
            lost,
            room: [
                room(canvas.width(), lost[0]),
                room(canvas.height(), lost[1]),
            ],
        }
    }

    fn fill(&self, ink: &gdk::RGBA, [x, y, wide, high]: [f64; 4]) {
        let [left, top] = self.lost;
        let place = [left + x, top + y, wide, high].map(|at| (at / self.scale) as f32);
        let [x, y, wide, high] = place;
        self.snapshot
            .append_color(ink, &graphene::Rect::new(x, y, wide, high));
    }

    pub fn flood(&self, ink: &gdk::RGBA) {
        let [wide, high] = self.room;
        self.fill(ink, [0.0, 0.0, wide, high]);
    }

    pub fn edge(&self, ink: &gdk::RGBA) {
        let thin = self.scale.floor().max(1.0);
        let [wide, high] = self.room;
        self.fill(ink, [0.0, 0.0, wide, thin]);
        self.fill(ink, [0.0, high - thin, wide, thin]);
        self.fill(ink, [0.0, 0.0, thin, high]);
        self.fill(ink, [wide - thin, 0.0, thin, high]);
    }

    pub fn picture(&self, ink: &gdk::RGBA, rows: &Rows, dot: i32) {
        let dot = (f64::from(dot) * self.scale + NEAR).floor().max(1.0);
        let size = dot * SIDE as f64;
        let [left, top] = self.room.map(|room| ((room - size) / 2.0).round());
        for (y, row) in rows.iter().enumerate() {
            let lit = |x: &usize| (row >> (SIDE - 1 - x)) & 1 == 1;
            let mut at = 0;
            while let Some(from) = (at..SIDE).find(lit) {
                let to = (from..SIDE).find(|x| !lit(x)).unwrap_or(SIDE);
                let [x, y, long] = [from, y, to - from].map(|dots| dots as f64 * dot);
                self.fill(ink, [left + x, top + y, long, dot]);
                at = to;
            }
        }
    }
}
