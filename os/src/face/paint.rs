use os_core::desk::{Desk, Page};
use os_core::rows::{Button, Entry, Kind, Row};
use ratatui::text::{Line, Span};
use solanum_common::words::t;

use super::screen::Drawn;
use super::text::{bar, bold, cut, dim, flip, marked, pad, tail, wide, wrap};

const LABEL: usize = 30;
const NOTE: usize = 5;
const HELP: usize = 2;
const HEAD: usize = 2;
const MARKER: usize = 2;

#[derive(Default)]
pub struct Place {
    pub at: usize,
    pub top: usize,
    pub scrolled: bool,
    pub leaves: bool,
}

#[derive(Default)]
struct Body {
    lines: Vec<Line<'static>>,
    first: usize,
    last: usize,
    cursor: usize,
}

fn started(on: bool) -> Span<'static> {
    Span::raw(if on { "> " } else { "  " })
}

fn entry(entry: &Entry, typed: &str, on: bool, width: usize) -> (Line<'static>, usize) {
    let label = format!("{} ", pad(&entry.label, LABEL));
    let start = MARKER + wide(&label);
    let room = width.saturating_sub(start + 2);
    let writes = matches!(entry.kind, Kind::Text | Kind::Secret);
    let value = match entry.kind {
        Kind::Secret if on => tail(&"*".repeat(typed.chars().count()), room),
        Kind::Text | Kind::Secret => tail(&entry.value, room),
        Kind::Pick | Kind::Switch => cut(&entry.value, room),
    };
    let cursor = if writes { start + wide(&value) } else { MARKER };
    let shown = match on {
        true => flip(format!("{value} ")),
        false => Span::raw(value),
    };
    let line = Line::from(vec![started(on), Span::raw(label), shown]);
    (line, cursor)
}

fn button(button: &Button, on: bool, width: usize) -> Line<'static> {
    let label = match button.chosen {
        Some(true) => format!("(*) {}", button.label),
        Some(false) => format!("( ) {}", button.label),
        None if button.value.is_empty() => format!("[ {} ]", button.label),
        None => format!("{} {}", pad(&button.label, LABEL), button.value),
    };
    let off = match &button.off {
        Some(_) => t(" is off", &[]),
        None => String::new(),
    };
    let room = width.saturating_sub(MARKER + wide(&off) + 1);
    let label = cut(&label, room);
    let shown = match on {
        true => flip(label),
        false => Span::raw(label),
    };
    Line::from(vec![started(on), shown, Span::raw(off)])
}

fn body(desk: &Desk, at: usize, width: usize) -> Body {
    let mut body = Body::default();
    let mut count = 0;
    for row in desk.rows() {
        let start = body.lines.len();
        let on = row.takes_keys() && count == at;
        count += usize::from(row.takes_keys());
        let mut cursor = MARKER;
        match &row {
            Row::Gap => body.lines.push(Line::default()),
            Row::Heading(text) => body.lines.push(Line::from(bold(cut(text, width)))),
            Row::Key(text) => body.lines.push(Line::from(bold(format!("  {text}")))),
            Row::Words(text) => body
                .lines
                .extend(wrap(text, width).into_iter().map(Line::from)),
            Row::Mark(status, text) => body.lines.extend(marked(*status, text, width)),
            Row::Bar(percent) => body.lines.push(bar(*percent)),
            Row::Entry(one) => {
                let (line, place) = entry(one, desk.typed_in(one.field), on, width);
                cursor = place;
                body.lines.push(line);
            }
            Row::Button(one) => body.lines.push(button(one, on, width)),
        }
        if on {
            (body.first, body.last, body.cursor) = (start, body.lines.len(), cursor);
        }
    }
    body
}

fn head(desk: &Desk, width: usize) -> Vec<Line<'static>> {
    let place = match desk.page.place() {
        Some((at, all)) if !desk.reviewing => t("%d of %d", &[&at, &all]),
        Some(_) => t("opened from the review", &[]),
        None => String::new(),
    };
    let title = t("SolanumOS installer", &[]);
    let title = format!("{title} · {}", desk.page.title());
    let gap = width.saturating_sub(wide(&title) + wide(&place)).max(1);
    let head = vec![bold(title), Span::raw(" ".repeat(gap)), dim(place)];
    vec![Line::from(head), Line::default()]
}

fn keys(desk: &Desk, row: Option<&Row>, leaves: bool) -> String {
    let does = match row {
        Some(Row::Entry(entry)) => match entry.kind {
            Kind::Text | Kind::Secret => "Type · Ctrl+U clears",
            Kind::Pick => "Enter opens the list",
            Kind::Switch => "Space turns it on or off",
        },
        _ => "Enter chooses",
    };
    let leaves = match desk.page {
        Page::Installing => "Esc stops",
        Page::Welcome if leaves => "Page Up Page Down scroll · Esc leaves",
        Page::Welcome | Page::Done | Page::Stopped => "Page Up Page Down scroll",
        _ => "Page Up Page Down scroll · Esc goes back",
    };
    [does, "Up Down move", leaves]
        .map(|text| t(text, &[]))
        .join(" · ")
}

fn foot(desk: &Desk, row: Option<&Row>, leaves: bool, width: usize) -> Vec<Line<'static>> {
    let help = match row {
        Some(Row::Entry(entry)) => entry.help.clone(),
        Some(Row::Button(button)) => button.off.clone().unwrap_or_else(|| button.help.clone()),
        _ => String::new(),
    };
    let help = match (desk.page, desk.progress.log.last()) {
        (Page::Installing, Some(line)) => cut(line, width),
        _ => help,
    };
    let mut lines = vec![Line::default()];
    match &desk.note {
        Some((status, text)) => lines.extend(marked(*status, text, width).into_iter().take(NOTE)),
        None => {
            let mut help = wrap(&help, width);
            help.resize(HELP, String::new());
            lines.extend(help.into_iter().map(|line| Line::from(dim(line))));
        }
    }
    lines.push(Line::from(dim(cut(&keys(desk, row, leaves), width))));
    lines
}

pub fn page(desk: &Desk, place: &mut Place, size: (usize, usize)) -> Drawn {
    let (width, height) = size;
    let at = place.at;
    let rows = desk.rows();
    let row = rows.iter().filter(|row| row.takes_keys()).nth(at);
    let foot = foot(desk, row, place.leaves, width);
    let mut lines = head(desk, width);
    let room = height.saturating_sub(HEAD + foot.len()).max(1);
    let mut body = body(desk, at, width);
    if let (Page::Installing, Some(running)) = (desk.page, desk.progress.running()) {
        (body.first, body.last, body.cursor) = (running, running + 2, 0);
    }
    place.top = match place.scrolled {
        true => place.top.min(body.lines.len().saturating_sub(room)),
        false => body.last.saturating_sub(room),
    };
    let top = place.top;
    let seen = body.first >= top && body.first < top + room;
    let cursor = match seen {
        true => (body.cursor, HEAD + body.first - top),
        false => (0, HEAD),
    };
    let shown = body.lines.into_iter().skip(top).take(room);
    lines.extend(shown);
    lines.resize(height.saturating_sub(foot.len()), Line::default());
    lines.extend(foot);
    Drawn { lines, cursor }
}
