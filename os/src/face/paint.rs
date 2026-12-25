use os_core::answers::Field;
use os_core::desk::{Desk, Page};
use os_core::rows::{Act, Button, Entry, Kind, Row};
use ratatui::text::{Line, Span};
use solanum_common::status::Status;
use solanum_common::words::t;

use super::screen::Drawn;
use super::sheet::{Body, Sheet};
use super::text::{bold, cut, dim, flip, marked, pad, step, tail, tied, wide, wrap};

const GAP: usize = 3;
const BOX: usize = 26;
const NAME: usize = 14;
const NOTE: usize = 5;
const HELP: usize = 2;
const PICKED: usize = 4;
const BELOW: usize = 1;

#[derive(Default)]
pub struct Place {
    pub at: usize,
    pub top: usize,
    pub scrolled: bool,
    pub leaves: bool,
}

struct Painter<'a> {
    sheet: &'a Sheet,
    disk: &'a str,
    labels: usize,
    body: Body,
}

fn sign(on: bool) -> &'static str {
    if on { ">" } else { "" }
}

fn alone(field: Field) -> bool {
    matches!(field, Field::Typed | Field::Back)
}

fn labels(rows: &[Row]) -> usize {
    let label = |row: &Row| match row {
        Row::Entry(entry) if !alone(entry.field) => wide(&entry.label),
        Row::Button(button) if !button.value.is_empty() => wide(&button.label),
        Row::Fact(label, _) => wide(label),
        _ => 0,
    };
    rows.iter().map(label).max().unwrap_or(0) + GAP
}

impl Painter<'_> {
    fn add(&mut self, sign: &str, words: Vec<Span<'static>>) {
        self.body.lines.push(self.sheet.line(sign, words));
    }

    fn begun(&self) -> bool {
        !self.body.lines.is_empty()
    }

    fn words(&mut self, text: &str, loud: bool) {
        for line in wrap(text, self.sheet.width) {
            let line = if loud { Span::raw(line) } else { dim(line) };
            self.add("", vec![line]);
        }
    }

    fn fact(&mut self, label: &str, value: &str) {
        let labels = self.labels;
        let lines = wrap(value, self.sheet.width.saturating_sub(labels));
        for (at, line) in lines.into_iter().enumerate() {
            let label = if at == 0 { label } else { "" };
            self.add("", vec![dim(pad(label, labels)), Span::raw(line)]);
        }
    }

    fn answer(&mut self, label: &str, value: &str, on: bool) {
        let labels = self.labels;
        let lines = wrap(value, self.sheet.width.saturating_sub(labels + 1));
        for (at, line) in lines.into_iter().enumerate() {
            let label = if at == 0 { label } else { "" };
            match on {
                true => {
                    let label = Span::raw(pad(label, labels - 1));
                    self.add(sign(at == 0), vec![label, flip(format!(" {line} "))]);
                }
                false => self.add("", vec![dim(pad(label, labels)), Span::raw(line)]),
            }
        }
    }

    fn typed(&mut self, entry: &Entry, on: bool) {
        let (labels, long) = match alone(entry.field) {
            true => (wide(&entry.label) + GAP, NAME),
            false => (self.labels, BOX),
        };
        let room = self.sheet.width.saturating_sub(labels + 1);
        let value = tail(&entry.value, room);
        if on {
            let label = Span::raw(pad(&entry.label, labels - 1));
            let shown = flip(pad(&format!(" {value} "), long));
            self.add(sign(true), vec![label, shown]);
            self.body.cursor = Some(labels + wide(&value));
            return;
        }
        let (start, shown) = match value.is_empty() {
            true => (labels - 1, dim("░".repeat(long))),
            false => (labels, Span::raw(value)),
        };
        self.add("", vec![dim(pad(&entry.label, start)), shown]);
    }

    fn button(&mut self, button: &Button, on: bool) {
        let chosen = match button.chosen {
            Some(true) => "(*) ",
            Some(false) => "( ) ",
            None => {
                let label = format!("[ {} ]", button.label);
                let label = cut(&label, self.sheet.width);
                let shown = match (on, &button.off) {
                    (true, _) => flip(label),
                    (false, Some(_)) => dim(label),
                    (false, None) => Span::raw(label),
                };
                return self.add(sign(on), vec![shown]);
            }
        };
        let lines = wrap(&button.label, self.sheet.width.saturating_sub(PICKED));
        for (at, line) in lines.into_iter().enumerate() {
            let start = if at == 0 { chosen } else { "" };
            let line = pad(start, PICKED) + &line;
            let shown = if on { flip(line) } else { Span::raw(line) };
            self.add(sign(on && at == 0), vec![shown]);
        }
    }

    fn erased(&mut self, text: &str) {
        let blank = self.sheet.slab("");
        self.body.lines.push(blank.clone());
        for line in wrap(&tied(text, self.disk), self.sheet.width) {
            self.body.lines.push(self.sheet.slab(&line));
        }
        self.body.lines.push(blank);
    }

    fn row(&mut self, row: &Row, on: bool, page: Page) {
        match row {
            Row::Gap => self.body.lines.push(Line::default()),
            Row::Heading(text) => self.add("", vec![bold(cut(text, self.sheet.width))]),
            Row::Key(text) => self.add("", vec![bold(format!("  {text}"))]),
            Row::Words(text) => self.words(text, !page.asks()),
            Row::Loud(text) => self.words(text, true),
            Row::Fact(label, value) => self.fact(label, value),
            Row::Mark(Status::Warn, text) if page == Page::Review => self.erased(text),
            Row::Mark(Status::Fail, text) if page == Page::Stopped && self.begun() => {
                self.words(text, true);
            }
            Row::Mark(status, text) => {
                let lines = marked(self.sheet, *status, &tied(text, self.disk));
                self.body.lines.extend(lines);
            }
            Row::Bar(_) => {}
            Row::Entry(entry) => match entry.kind {
                Kind::Text | Kind::Secret => self.typed(entry, on),
                Kind::Pick | Kind::Switch => self.answer(&entry.label, &entry.value, on),
            },
            Row::Button(button) if button.value.is_empty() => self.button(button, on),
            Row::Button(button) => self.answer(&button.label, &button.value, on),
        }
    }
}

fn apart(above: &Row, row: &Row) -> bool {
    match (above, row) {
        (_, Row::Gap | Row::Key(_)) => false,
        (Row::Key(_), _) => true,
        (Row::Words(_) | Row::Mark(Status::Fail, _), Row::Button(_)) => true,
        _ => false,
    }
}

fn percent(row: Option<&Row>) -> Option<u64> {
    match row {
        Some(Row::Bar(percent)) => Some(*percent),
        _ => None,
    }
}

fn body(sheet: &Sheet, desk: &Desk, rows: &[Row], at: usize) -> Body {
    let mut painter = Painter {
        sheet,
        disk: desk.picked().map_or("", |disk| disk.words.as_str()),
        labels: labels(rows),
        body: Body::default(),
    };
    let (mut above, mut count) = (&Row::Gap, 0);
    for row in rows {
        if apart(above, row) {
            painter.body.lines.push(Line::default());
        }
        above = row;
        let start = painter.body.lines.len();
        if start == 0 && *row == Row::Gap {
            continue;
        }
        let on = row.takes_keys() && count == at;
        count += usize::from(row.takes_keys());
        painter.row(row, on, desk.page);
        if on {
            (painter.body.first, painter.body.last) = (start, painter.body.lines.len());
        }
    }
    painter.body
}

fn steps(sheet: &Sheet, rows: &[Row], at: usize, room: usize) -> Body {
    let (mut lines, mut buttons, mut running) = (Vec::new(), Vec::new(), None);
    for (place, row) in rows.iter().enumerate() {
        match row {
            Row::Mark(status, text) => {
                if *status == Status::Running {
                    running.get_or_insert(lines.len());
                }
                lines.extend(step(sheet, *status, text, percent(rows.get(place + 1))));
            }
            Row::Button(_) => buttons.push(row.clone()),
            _ => {}
        }
    }
    if lines.len() + buttons.len() < room {
        lines.push(Line::default());
    }
    let mut painter = Painter {
        sheet,
        disk: "",
        labels: GAP,
        body: Body {
            lines,
            ..Body::default()
        },
    };
    for (place, row) in buttons.iter().enumerate() {
        painter.row(row, place == at, Page::Installing);
    }
    let first = running.unwrap_or_default();
    (painter.body.first, painter.body.last) = (first, first + 1);
    painter.body
}

fn head(sheet: &Sheet, desk: &Desk) -> Line<'static> {
    let marks = &desk.progress.marks;
    let begun = marks.iter().rposition(|mark| mark.status != Status::NotRun);
    let place = match desk.page.place() {
        Some((at, all)) if !desk.reviewing => t("%d of %d", &[&at, &all]),
        Some(_) => t("opened from the review", &[]),
        None if desk.page == Page::Installing => {
            t("%d of %d", &[&(begun.unwrap_or(0) + 1), &marks.len()])
        }
        None => String::new(),
    };
    let start = format!("{} · ", t("SolanumOS installer", &[]));
    let title = desk.page.title();
    let used = wide(&start) + wide(&title) + wide(&place);
    let gap = " ".repeat(sheet.width.saturating_sub(used).max(1));
    sheet.line(
        "",
        vec![dim(start), bold(title), Span::raw(gap), dim(place)],
    )
}

fn answers_above(desk: &Desk, row: Option<&Row>) -> bool {
    let last = match row {
        Some(Row::Entry(entry)) => entry.field == Field::Typed,
        Some(Row::Button(button)) => button.act == Act::Install,
        _ => false,
    };
    desk.page == Page::Review && last
}

fn keys(desk: &Desk, row: Option<&Row>, leaves: bool, scrolls: bool) -> String {
    let does = match row {
        Some(Row::Entry(entry)) => match entry.kind {
            Kind::Text | Kind::Secret => "Type · Ctrl+U clear",
            Kind::Pick => "Enter open the list",
            Kind::Switch => "Space on or off",
        },
        _ => "Enter choose",
    };
    let scroll = scrolls.then_some("PgUp PgDn scroll");
    let leave = match desk.page {
        Page::Installing => (!desk.progress.stopping).then_some("Esc stop"),
        _ if desk.reviewing => Some("Esc back to the review"),
        Page::Welcome => leaves.then_some("Esc leave"),
        Page::Done | Page::Stopped => None,
        _ => Some("Esc go back"),
    };
    let moves = match answers_above(desk, row) {
        true => "Up change an answer",
        false => "Up Down move",
    };
    let all = [Some(does), Some(moves), scroll, leave].into_iter();
    let all: Vec<String> = all.flatten().map(|text| t(text, &[])).collect();
    all.join(" · ")
}

fn looking(desk: &Desk, rows: &mut Vec<Row>) -> Option<String> {
    let looking = match rows.last() {
        Some(Row::Mark(Status::Running, text)) if desk.page != Page::Installing => text.clone(),
        _ => return None,
    };
    rows.pop();
    if rows.last() == Some(&Row::Gap) {
        rows.pop();
    }
    Some(looking)
}

fn help(sheet: &Sheet, desk: &Desk, row: Option<&Row>, looks: Option<&str>) -> Vec<Line<'static>> {
    if let Some((status, text)) = &desk.note {
        let mut lines = marked(sheet, *status, text);
        lines.truncate(NOTE);
        lines.resize(lines.len().max(HELP), Line::default());
        return lines;
    }
    if let (Page::Installing, Some(line)) = (desk.page, desk.progress.log.last()) {
        let line = cut(line, sheet.width);
        return vec![sheet.line("", vec![dim(line)]), Line::default()];
    }
    let help = match row {
        Some(Row::Entry(entry)) => entry.help.clone(),
        Some(Row::Button(button)) => button.off.clone().unwrap_or_else(|| button.help.clone()),
        _ => String::new(),
    };
    let line = |line: String| sheet.line("", vec![Span::raw(line)]);
    let mut lines: Vec<Line> = wrap(&help, sheet.width).into_iter().map(line).collect();
    if let Some(text) = looks {
        lines.extend(marked(sheet, Status::Running, text));
    }
    lines.resize(lines.len().max(HELP), Line::default());
    lines
}

pub fn page(desk: &Desk, place: &mut Place, size: (usize, usize)) -> Drawn {
    let sheet = Sheet::on(size);
    let mut rows = desk.rows();
    let looks = looking(desk, &mut rows);
    let row = rows.iter().filter(|row| row.takes_keys()).nth(place.at);
    let mut foot = help(&sheet, desk, row, looks.as_deref());
    if looks.is_none() && foot.last().is_some_and(|line| line.width() > 0) {
        foot.push(Line::default());
    }
    let room = sheet.room(foot.len() + 1);
    let body = match desk.page {
        Page::Installing => steps(&sheet, &rows, place.at, room),
        _ => body(&sheet, desk, &rows, place.at),
    };
    let most = body.lines.len().saturating_sub(room);
    let keys = keys(desk, row, place.leaves, most > 0);
    foot.push(sheet.line("", vec![dim(cut(&keys, sheet.width))]));
    place.top = match place.scrolled {
        true => place.top.min(most),
        false => body
            .last
            .saturating_add(BELOW)
            .min(body.lines.len())
            .saturating_sub(room),
    };
    sheet.drawn(head(&sheet, desk), body, foot, place.top)
}
