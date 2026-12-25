use solanum_common::look::gtk;
use solanum_common::look::gtk::gdk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::crop::Crop;
use crate::spread::grown;

const QUARTER: i32 = 16;
const HIGH: i32 = 56;
const GAP: i32 = 8;
const LETTER: i32 = 4;
const ROWS: [(Key, u32, &str, Key); 3] = [
    (("Tab", 6), 24, "QWERTYUIOP[]", ("\\", 6)),
    (("Caps", 7), 38, "ASDFGHJKL;'", ("Enter", 9)),
    (("Shift", 9), 52, "ZXCVBNM,./", ("Shift", 11)),
];
const LAST: [Key; 7] = [
    ("Ctrl", 6),
    ("Super", 7),
    ("Alt", 6),
    ("Space", 23),
    ("Alt", 6),
    ("Menu", 6),
    ("Ctrl", 6),
];
const LIT: &str = "Super";

type Key = (&'static str, i32);

fn cap(text: &str, quarters: i32) -> gtk::Label {
    let cap = gtk::Label::new(Some(text));
    cap.add_css_class("cap");
    let size = [quarters * QUARTER - GAP, HIGH].map(|size| grown(&cap, size));
    cap.set_size_request(size[0], size[1]);
    cap
}

fn letter(code: u32, usual: char) -> String {
    let display = gdk::Display::default();
    let keys = display.and_then(|display| display.map_keycode(code));
    let mut keys = keys.into_iter().flatten();
    let plain = keys.find(|(entry, _)| (entry.group(), entry.level()) == (0, 0));
    let found = plain.and_then(|(_, key)| key.to_unicode());
    let found = found.filter(|letter| !letter.is_control() && !letter.is_whitespace());
    found.unwrap_or(usual).to_uppercase().collect()
}

fn named((name, quarters): Key) -> gtk::Label {
    let cap = cap(&t(name, &[]), quarters);
    if name == LIT {
        cap.add_css_class("lit");
    }
    cap
}

fn line(caps: impl IntoIterator<Item = gtk::Label>) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
    caps.into_iter().for_each(|cap| line.append(&cap));
    line
}

pub fn board() -> gtk::Box {
    let keys = gtk::Box::new(gtk::Orientation::Vertical, GAP);
    for (first, code, letters, last) in ROWS {
        let letters = (code..).zip(letters.chars());
        let letters = letters.map(|(code, usual)| cap(&letter(code, usual), LETTER));
        let row = [named(first)].into_iter().chain(letters);
        keys.append(&line(row.chain([named(last)])));
    }
    keys.append(&line(LAST.map(named)));
    let board = gtk::Box::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .overflow(gtk::Overflow::Hidden)
        .can_target(false)
        .build();
    board.add_css_class("board");
    board.set_layout_manager(Some(Crop::default()));
    board.append(&keys);
    board
}
