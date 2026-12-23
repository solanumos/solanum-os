use std::env;
use std::sync::OnceLock;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use solanum_common::status::Status;

use super::sheet::Sheet;

const BAR: usize = 24;
const TAG: usize = 6;
const PERCENT: usize = 6;
const TIE: &str = "\u{a0}";

pub fn console() -> bool {
    static CONSOLE: OnceLock<bool> = OnceLock::new();
    *CONSOLE.get_or_init(|| env::var("TERM").is_ok_and(|term| term == "linux"))
}

pub fn wide(text: &str) -> usize {
    Span::raw(text).width()
}

fn split(text: &str, room: usize) -> (&str, &str) {
    let mut used = 0;
    for (at, letter) in text.char_indices() {
        used += wide(letter.encode_utf8(&mut [0; 4]));
        if used > room {
            return text.split_at(at);
        }
    }
    (text, "")
}

pub fn cut(text: &str, room: usize) -> String {
    if wide(text) <= room {
        return text.to_string();
    }
    let (kept, _) = split(text, room.saturating_sub(3));
    format!("{}...", kept.trim_end())
}

pub fn tail(text: &str, room: usize) -> String {
    let mut kept = text;
    while wide(kept) > room {
        let mut letters = kept.chars();
        letters.next();
        kept = letters.as_str();
    }
    kept.to_string()
}

pub fn pad(text: &str, room: usize) -> String {
    let blank = room.saturating_sub(wide(text));
    format!("{text}{}", " ".repeat(blank))
}

fn wrap_line(text: &str, room: usize, lines: &mut Vec<String>) {
    let mut line = String::new();
    for (at, word) in text.split(' ').enumerate() {
        if !line.is_empty() && wide(&line) + 1 + wide(word) > room {
            lines.push(std::mem::take(&mut line));
        } else if at > 0 {
            line.push(' ');
        }
        line.push_str(word);
        while wide(&line) > room {
            let (first, rest) = split(&line, room);
            let (first, rest) = (first.to_string(), rest.to_string());
            lines.push(first);
            line = rest;
        }
    }
    lines.push(line);
}

pub fn wrap(text: &str, room: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.split('\n') {
        wrap_line(line, room.max(2), &mut lines);
    }
    lines.iter().map(|line| line.replace(TIE, " ")).collect()
}

pub fn tied(text: &str, name: &str) -> String {
    match name {
        "" => text.to_string(),
        name => text.replace(name, &name.replace(' ', TIE)),
    }
}

pub fn dim(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::new().add_modifier(Modifier::DIM))
}

pub fn bold(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::new().add_modifier(Modifier::BOLD))
}

pub fn flip(text: impl Into<String>) -> Span<'static> {
    Span::styled(text.into(), Style::new().add_modifier(Modifier::REVERSED))
}

fn tagged(status: Status, text: &str, width: usize) -> Vec<(&'static str, String)> {
    let lines = wrap(text, width.saturating_sub(TAG)).into_iter();
    let line = |(at, line): (usize, String)| match at {
        0 => (status.square(), pad(&status.caps(), TAG) + &line),
        _ => ("", " ".repeat(TAG) + &line),
    };
    lines.enumerate().map(line).collect()
}

pub fn marked(sheet: &Sheet, status: Status, text: &str) -> Vec<Line<'static>> {
    let lines = tagged(status, text, sheet.width).into_iter();
    let line = |(sign, words): (&str, String)| match status {
        Status::Fail => sheet.slab(&words),
        _ => sheet.line(sign, vec![Span::raw(words)]),
    };
    lines.map(line).collect()
}

fn bar(percent: usize, room: usize) -> String {
    let (full, empty) = match console() {
        true => ("█", "░"),
        false => ("■", "□"),
    };
    let long = BAR.min(room.saturating_sub(PERCENT));
    let filled = percent.min(100) * long / 100;
    let bar = full.repeat(filled) + &empty.repeat(long - filled);
    format!("{bar} {percent:>4}%")
}

pub fn step(sheet: &Sheet, status: Status, text: &str, percent: Option<u64>) -> Vec<Line<'static>> {
    let bar = percent.map(|percent| bar(percent as usize, sheet.width / 2));
    let bar = bar.unwrap_or_default();
    let room = sheet.width.saturating_sub(wide(&bar));
    let mut lines = tagged(status, text, room);
    if let Some((_, first)) = lines.first_mut() {
        *first = pad(first, room) + &bar;
    }
    let line = |(sign, words): (&str, String)| match status {
        Status::Fail => sheet.slab(&words),
        Status::Running | Status::Warn => sheet.line(sign, vec![Span::raw(words)]),
        _ => sheet.line(sign, vec![dim(words)]),
    };
    lines.into_iter().map(line).collect()
}
