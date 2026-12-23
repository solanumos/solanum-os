use os_core::disks::size;
use os_core::recovery;
use os_core::report::{Erased, Part};
use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::{gtk::cairo, hatch};
use solanum_common::words::t;

use crate::code;
use crate::pane::label;

const DEVICES: &str = "/dev/";
const GAP: i32 = 8;
const WIDER: i32 = 32;
const BAND: i32 = 16;
const MOST: usize = 6;
const QUIET: usize = 2;
const UNIT: i32 = 5;
const LINE: usize = 2;

fn go_too(parts: &[Part]) -> String {
    let words = match parts.len() {
        1 => "This partition is erased too:",
        _ => "These partitions are erased too:",
    };
    t(words, &[])
}

pub fn gone(erased: &Erased) -> String {
    let parts = erased.partitions.iter();
    let parts: Vec<String> = parts.map(|part| part.words.replace(" · ", ", ")).collect();
    match parts.is_empty() {
        true => String::new(),
        false => format!("{} {}", go_too(&erased.partitions), parts.join(". ")),
    }
}

fn part(part: &Part) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, WIDER);
    let short = part.path.strip_prefix(DEVICES).unwrap_or(&part.path);
    let name = label(&format!("{short} · {}", part.title), "part");
    name.set_hexpand(true);
    let much = label(&size(part.size), "detail");
    much.set_wrap(false);
    line.append(&name);
    line.append(&much);
    line
}

pub fn erased(erased: &Erased, name: &str, about: &str) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
    words.add_css_class("inside");
    words.append(&label(name, "title"));
    words.append(&label(about, "about"));
    let parts = gtk::Box::new(gtk::Orientation::Vertical, GAP / 2);
    parts.add_css_class("parts");
    parts.append(&label(&go_too(&erased.partitions), "goes"));
    for each in erased.partitions.iter().take(MOST) {
        parts.append(&part(each));
    }
    let more = erased.partitions.len().saturating_sub(MOST);
    if more > 0 {
        parts.append(&label(&t("and %d more", &[&more]), "about"));
    }
    if !erased.partitions.is_empty() {
        words.append(&parts);
    }
    let band = hatch();
    band.set_content_height(BAND);
    let tile = gtk::Box::new(gtk::Orientation::Vertical, 0);
    tile.add_css_class("erased");
    tile.append(&band);
    tile.append(&words);
    tile
}

fn paint(cr: &cairo::Context, squares: &[Vec<bool>], width: i32, height: i32) {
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

fn drawn(squares: Vec<Vec<bool>>) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .accessible_role(gtk::AccessibleRole::Img)
        .valign(gtk::Align::Start)
        .build();
    let name = t("Your recovery key as a QR code, for a phone", &[]);
    area.update_property(&[Property::Label(&name)]);
    let side = i32::try_from(squares.len() + 2 * QUIET).unwrap_or(0) * UNIT;
    area.set_content_width(side);
    area.set_content_height(side);
    area.set_draw_func(move |_, cr, width, height| paint(cr, &squares, width, height));
    area
}

pub fn key(key: &str) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, GAP);
    words.set_hexpand(true);
    words.set_valign(gtk::Align::Center);
    for line in halves(key) {
        let line = label(&line, "title");
        line.set_wrap(false);
        words.append(&line);
    }
    let tile = gtk::Box::new(gtk::Orientation::Horizontal, WIDER);
    tile.add_css_class("handed");
    tile.append(&words);
    if let Some(squares) = code::squares(key) {
        tile.append(&drawn(squares));
    }
    tile
}

pub fn halves(key: &str) -> Vec<String> {
    let groups: Vec<&str> = key.split('-').collect();
    let last = groups.len().div_ceil(LINE);
    let line = |(at, pair): (usize, &[&str])| {
        let end = if at + 1 < last { "-" } else { "" };
        format!("{}{end}", pair.join("-"))
    };
    groups.chunks(LINE).enumerate().map(line).collect()
}

pub fn spelled(key: &str) -> String {
    let apart = |group: &str| {
        let letters: Vec<String> = group.chars().map(String::from).collect();
        letters.join(" ")
    };
    let groups: Vec<String> = key.split('-').map(apart).collect();
    match recovery::valid(key) {
        true => t("Your recovery key: %s", &[&groups.join(", ")]),
        false => key.to_string(),
    }
}
