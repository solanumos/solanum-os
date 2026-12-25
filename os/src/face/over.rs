use crossterm::event::{KeyCode, KeyEvent};
use os_core::answers::Field;
use os_core::choices::Choice;
use os_core::desk::Question;
use os_core::disks::Stick;
use os_core::sticks::KEEPS;
use ratatui::text::{Line, Span};
use solanum_common::words::t;

use super::press::{clears, rubs, typed};
use super::screen::Drawn;
use super::sheet::{Body, Sheet};
use super::text::{bold, cut, dim, flip, wide, wrap};

const FAR: isize = 10;
const FIND: usize = 2;

pub enum What {
    Field(Field),
    Stick(&'static str, Vec<Stick>),
}

pub struct Picker {
    pub what: What,
    title: String,
    items: Vec<Choice>,
    typed: String,
    at: usize,
    top: usize,
}

pub struct Ask {
    pub question: Question,
    at: usize,
}

pub struct View {
    title: String,
    lines: Option<Vec<String>>,
    top: usize,
    last: usize,
    follows: bool,
}

pub enum Over {
    Picker(Picker),
    Ask(Ask),
    View(View),
}

pub enum Picked {
    Nothing,
    Back,
    Item(usize),
}

fn item(sheet: &Sheet, text: &str, on: bool) -> Line<'static> {
    let text = cut(text, sheet.width);
    match on {
        true => sheet.line(">", vec![flip(text)]),
        false => sheet.line("", vec![Span::raw(text)]),
    }
}

fn head(sheet: &Sheet, title: &str, beside: &str) -> Line<'static> {
    let title = cut(title, sheet.width.saturating_sub(wide(beside) + 1));
    let gap = sheet.width.saturating_sub(wide(&title) + wide(beside));
    let gap = Span::raw(" ".repeat(gap));
    sheet.line("", vec![bold(title), gap, dim(beside.to_string())])
}

fn foot(sheet: &Sheet, keys: &str) -> Vec<Line<'static>> {
    vec![sheet.line("", vec![dim(t(keys, &[]))])]
}

fn walked(at: usize, by: isize, count: usize) -> usize {
    at.saturating_add_signed(by).min(count.saturating_sub(1))
}

fn step(key: &KeyEvent) -> Option<isize> {
    match key.code {
        KeyCode::Up | KeyCode::BackTab => Some(-1),
        KeyCode::Down | KeyCode::Tab => Some(1),
        KeyCode::PageUp => Some(-FAR),
        KeyCode::PageDown => Some(FAR),
        KeyCode::Home => Some(isize::MIN),
        KeyCode::End => Some(isize::MAX),
        _ => None,
    }
}

impl Picker {
    pub fn new(what: What, title: &str, items: Vec<Choice>, now: &str) -> Picker {
        let at = items.iter().position(|item| item.id == now).unwrap_or(0);
        Picker {
            what,
            title: title.to_string(),
            items,
            typed: String::new(),
            at,
            top: 0,
        }
    }

    pub fn write(&mut self, letter: char) {
        self.typed.push(letter);
        self.at = 0;
    }

    fn shown(&self) -> Vec<&Choice> {
        let found = |item: &&Choice| item.found(&self.typed);
        self.items.iter().filter(found).collect()
    }

    pub fn id(&self, at: usize) -> Option<String> {
        self.shown().get(at).map(|item| item.id.clone())
    }

    fn press(&mut self, key: &KeyEvent) -> Picked {
        let count = self.shown().len();
        if let Some(by) = step(key) {
            self.at = walked(self.at, by, count);
            return Picked::Nothing;
        }
        match key.code {
            KeyCode::Esc => return Picked::Back,
            KeyCode::Enter if count > 0 => return Picked::Item(self.at),
            _ if rubs(key) => {
                self.typed.pop();
                self.at = 0;
            }
            _ if clears(key) => {
                self.typed.clear();
                self.at = 0;
            }
            _ => {
                if let Some(letter) = typed(key) {
                    self.write(letter);
                }
            }
        }
        Picked::Nothing
    }

    fn draw(&mut self, size: (usize, usize)) -> Drawn {
        let sheet = Sheet::on(size);
        let mut foot = foot(&sheet, "Up Down move · Enter choose · Esc go back");
        if matches!(self.what, What::Stick(..)) {
            let keeps = sheet.line("", vec![Span::raw(t(KEEPS, &[]))]);
            foot.insert(0, Line::default());
            foot.insert(0, keeps);
        }
        let room = sheet.room(foot.len()).saturating_sub(FIND).max(1);
        let least = (self.at + 1).saturating_sub(room);
        self.top = self.top.min(self.at).max(least);
        let (at, top) = (self.at, self.top);
        let shown = self.shown();
        let find = t("Type to find it: %s", &[&""]);
        let end = wide(&find) + wide(&self.typed);
        let typed = vec![dim(find), Span::raw(self.typed.clone())];
        let mut body = Body {
            lines: vec![sheet.line("", typed), Line::default()],
            cursor: Some(end),
            ..Body::default()
        };
        if shown.is_empty() {
            let none = t("Nothing matches %s", &[&self.typed]);
            body.lines.push(sheet.line("", vec![Span::raw(none)]));
        } else {
            (body.first, body.cursor) = (FIND + at - top, None);
        }
        let items = shown.iter().enumerate().skip(top).take(room);
        let items = items.map(|(place, one)| item(&sheet, &one.label, place == at));
        body.lines.extend(items);
        let beside = match shown.len() {
            0 | 1 => String::new(),
            count => t("%d of %d", &[&(at + 1), &count]),
        };
        sheet.drawn(head(&sheet, &self.title, &beside), body, foot, 0)
    }
}

impl Ask {
    pub fn new(question: Question) -> Ask {
        Ask { question, at: 0 }
    }

    fn press(&mut self, key: &KeyEvent) -> Picked {
        match (step(key), key.code) {
            (Some(by), _) => self.at = walked(self.at, by, 2),
            (_, KeyCode::Esc) => return Picked::Back,
            (_, KeyCode::Enter) => return Picked::Item(self.at),
            _ => {}
        }
        Picked::Nothing
    }

    fn draw(&self, size: (usize, usize)) -> Drawn {
        let sheet = Sheet::on(size);
        let words = wrap(&self.question.words(), sheet.width).into_iter();
        let mut body = Body::default();
        let words = words.map(|line| sheet.line("", vec![Span::raw(line)]));
        body.lines.extend(words);
        body.lines.push(Line::default());
        body.first = body.lines.len() + self.at;
        for (at, answer) in self.question.answers().into_iter().enumerate() {
            let answer = format!("[ {answer} ]");
            body.lines.push(item(&sheet, &answer, at == self.at));
        }
        let foot = foot(&sheet, "Up Down move · Enter choose · Esc go back");
        sheet.drawn(head(&sheet, &self.question.title(), ""), body, foot, 0)
    }
}

impl View {
    pub fn log() -> View {
        View {
            title: t("The log", &[]),
            lines: None,
            top: 0,
            last: 0,
            follows: true,
        }
    }

    pub fn code(lines: Vec<String>) -> View {
        View {
            title: String::new(),
            lines: Some(lines),
            top: 0,
            last: 0,
            follows: false,
        }
    }

    fn press(&mut self, key: &KeyEvent) -> Picked {
        match (step(key), key.code) {
            (Some(by), _) => {
                self.top = self.top.saturating_add_signed(by).min(self.last);
                self.follows = self.lines.is_none() && self.top == self.last;
            }
            (_, KeyCode::Esc | KeyCode::Enter) => return Picked::Back,
            _ => {}
        }
        Picked::Nothing
    }

    fn picture(lines: &[String], (columns, rows): (usize, usize)) -> Drawn {
        let wide = lines.first().map_or(0, |line| wide(line));
        let left = " ".repeat(columns.saturating_sub(wide) / 2);
        let above = rows.saturating_sub(lines.len() + 1) / 2;
        let mut shown = vec![Line::default(); above];
        shown.extend(lines.iter().map(|line| Line::from(format!("{left}{line}"))));
        shown.truncate(rows.saturating_sub(1));
        shown.resize(rows.saturating_sub(1), Line::default());
        let keys = format!("{left}{}", t("Esc go back", &[]));
        shown.push(Line::from(dim(keys)));
        Drawn {
            lines: shown,
            cursor: (left.len(), rows.saturating_sub(1)),
        }
    }

    fn draw(&mut self, log: &[String], size: (usize, usize)) -> Drawn {
        if let Some(lines) = &self.lines {
            return View::picture(lines, size);
        }
        let sheet = Sheet::whole(size);
        let foot = foot(&sheet, "Up Down scroll · Esc go back");
        let room = sheet.room(foot.len());
        let all: Vec<String> = log
            .iter()
            .flat_map(|line| wrap(line, sheet.width))
            .collect();
        self.last = all.len().saturating_sub(room);
        if self.follows {
            self.top = self.last;
        }
        self.top = self.top.min(self.last);
        let line = |line: String| sheet.line("", vec![Span::raw(line)]);
        let mut body = Body {
            first: self.top,
            ..Body::default()
        };
        if self.follows {
            body.first = all.len().saturating_sub(1);
        }
        body.lines = all.into_iter().map(line).collect();
        sheet.drawn(head(&sheet, &self.title, ""), body, foot, self.top)
    }
}

impl Over {
    pub fn press(&mut self, key: &KeyEvent) -> Picked {
        match self {
            Over::Picker(picker) => picker.press(key),
            Over::Ask(ask) => ask.press(key),
            Over::View(view) => view.press(key),
        }
    }

    pub fn draw(&mut self, log: &[String], size: (usize, usize)) -> Drawn {
        match self {
            Over::Picker(picker) => picker.draw(size),
            Over::Ask(ask) => ask.draw(size),
            Over::View(view) => view.draw(log, size),
        }
    }
}
