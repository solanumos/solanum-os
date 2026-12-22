use std::env;
use std::sync::OnceLock;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use solanum_common::status::Status;
use solanum_common::words::t;

const BAR: u64 = 24;
const TAG: usize = 6;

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
    lines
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

fn square(status: Status) -> &'static str {
    match (status, console()) {
        (Status::Pass, _) => "■",
        (Status::Fail, false) => "▨",
        (Status::Warn, false) => "▧",
        (Status::Running, false) => "▩",
        (Status::NotRun, false) => "□",
        (Status::Fail | Status::Warn, true) => "▒",
        (Status::Running | Status::NotRun, true) => "░",
    }
}

fn word(status: Status) -> String {
    match status {
        Status::Running => t("RUNS", &[]),
        Status::NotRun => t("--", &[]),
        status => status.caps(),
    }
}

pub fn tag(status: Status) -> String {
    pad(&format!("{} {}", square(status), word(status)), TAG)
}

pub fn marked(status: Status, text: &str, width: usize) -> Vec<Line<'static>> {
    let gap = TAG + 2;
    let lines = wrap(text, width.saturating_sub(gap)).into_iter();
    let line = |(at, line): (usize, String)| {
        let start = if at == 0 { tag(status) } else { String::new() };
        let line = format!("{}{line}", pad(&start, gap));
        match status {
            Status::Fail => Line::from(flip(pad(&line, width))),
            Status::NotRun => Line::from(dim(line)),
            _ => Line::from(line),
        }
    };
    lines.enumerate().map(line).collect()
}

pub fn bar(percent: u64) -> Line<'static> {
    let (full, empty) = if console() {
        ("█", "░")
    } else {
        ("■", "□")
    };
    let filled = percent.min(100) * BAR / 100;
    let start = " ".repeat(TAG + 2);
    let bar = full.repeat(filled as usize) + &empty.repeat((BAR - filled) as usize);
    Line::from(format!("{start}{bar} {percent} %"))
}
