use crossterm::event::{KeyCode, KeyEvent};
use os_core::answers::Field;
use os_core::choices::Choice;
use os_core::desk::Question;
use os_core::disks::Stick;
use ratatui::text::{Line, Span};
use solanum_common::words::t;

use super::press::{clears, rubs, typed};
use super::screen::Drawn;
use super::text::{bold, cut, dim, flip, wide, wrap};

const FAR: isize = 10;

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

fn item(text: &str, on: bool, width: usize) -> Line<'static> {
    let text = cut(text, width.saturating_sub(3));
    match on {
        true => Line::from(vec![Span::raw(">"), flip(format!(" {text} "))]),
        false => Line::from(format!("  {text}")),
    }
}

fn ended(mut lines: Vec<Line<'static>>, height: usize, keys: &str) -> Vec<Line<'static>> {
    lines.truncate(height.saturating_sub(1));
    lines.resize(height.saturating_sub(1), Line::default());
    lines.push(Line::from(dim(keys.to_string())));
    lines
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

    fn draw(&mut self, width: usize, height: usize) -> Drawn {
        let room = height.saturating_sub(5).max(1);
        self.top = self
            .top
            .min(self.at)
            .max((self.at + 1).saturating_sub(room));
        let (at, top) = (self.at, self.top);
        let shown = self.shown();
        let find = t("Type to find it: %s", &[&self.typed]);
        let mut lines = vec![
            Line::from(bold(self.title.clone())),
            Line::from(find.clone()),
        ];
        lines.push(Line::default());
        if shown.is_empty() {
            lines.push(Line::from(t("Nothing has that in its name", &[])));
        }
        let items = shown.iter().enumerate().skip(top).take(room);
        lines.extend(items.map(|(place, one)| item(&one.label, place == at, width)));
        let cursor = match shown.is_empty() {
            true => (wide(&find), 1),
            false => (2, 3 + at - top),
        };
        let keys = t("Up Down move · Enter picks · Esc goes back", &[]);
        Drawn {
            lines: ended(lines, height, &keys),
            cursor,
        }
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

    fn draw(&self, width: usize, height: usize) -> Drawn {
        let mut lines = vec![Line::from(bold(self.question.title())), Line::default()];
        let words = wrap(&self.question.words(), width).into_iter();
        lines.extend(words.map(Line::from));
        lines.push(Line::default());
        let first = lines.len();
        let answers = self.question.answers().into_iter().enumerate();
        lines.extend(answers.map(|(at, answer)| item(&answer, at == self.at, width)));
        let keys = t("Up Down move · Enter chooses · Esc goes back", &[]);
        Drawn {
            lines: ended(lines, height, &keys),
            cursor: (2, first + self.at),
        }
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

    fn draw(&mut self, log: &[String], width: usize, height: usize) -> Drawn {
        let head = match self.title.is_empty() {
            true => Vec::new(),
            false => vec![Line::from(bold(self.title.clone())), Line::default()],
        };
        let start = head.len();
        let room = height.saturating_sub(start + 1).max(1);
        let all: Vec<String> = match &self.lines {
            Some(lines) => lines.clone(),
            None => log.iter().flat_map(|line| wrap(line, width)).collect(),
        };
        self.last = all.len().saturating_sub(room);
        if self.follows {
            self.top = self.last;
        }
        self.top = self.top.min(self.last);
        let shown = all.into_iter().skip(self.top).take(room).map(Line::from);
        let mut lines = head;
        lines.extend(shown);
        let cursor = match self.follows {
            true => (0, lines.len().saturating_sub(1)),
            false => (0, start),
        };
        let keys = t("Up Down scroll · Esc goes back", &[]);
        Drawn {
            lines: ended(lines, height, &keys),
            cursor,
        }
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

    pub fn draw(&mut self, log: &[String], width: usize, height: usize) -> Drawn {
        match self {
            Over::Picker(picker) => picker.draw(width, height),
            Over::Ask(ask) => ask.draw(width, height),
            Over::View(view) => view.draw(log, width, height),
        }
    }
}
