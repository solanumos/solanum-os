use std::cell::{Cell, RefCell};
use std::rc::Rc;

use os_core::answers::Field;
use os_core::desk::{Desk, YES};
use os_core::rows::{Act, Button, Entry, Kind};
use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::{Property, State};
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, pango};
use solanum_common::look::{Mark, Row};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::group::Group;
use crate::pane::label;
use crate::sheet::{Id, Item, Said};
use crate::tile;

const GAP: i32 = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Did {
    Act(Act),
    Write(Field, String),
    Open(Field),
    Left,
}

pub type Heard = Rc<dyn Fn(Did)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    Nothing,
    Press,
    Pick(Field),
    Flip,
    Write(Field),
}

pub struct Line {
    pub id: Id,
    pub row: Row,
    pub takes: Takes,
    shown: RefCell<Option<Item>>,
    own: Option<gtk::Label>,
    mark: Option<Mark>,
}

pub fn field_in(widget: &gtk::Widget) -> Option<gtk::Editable> {
    if let Some(field) = widget.downcast_ref::<gtk::Editable>() {
        return Some(field.clone());
    }
    let children = std::iter::successors(widget.first_child(), |child| child.next_sibling());
    children.into_iter().find_map(|child| field_in(&child))
}

pub fn letter(key: gdk::Key, held: gdk::ModifierType) -> Option<char> {
    let chord = gdk::ModifierType::CONTROL_MASK
        | gdk::ModifierType::ALT_MASK
        | gdk::ModifierType::SUPER_MASK;
    let letter = key.to_unicode().filter(|_| !held.intersects(chord));
    letter.filter(|letter| !letter.is_control() && !letter.is_whitespace())
}

pub fn typing(focus: Option<&gtk::Widget>) -> bool {
    focus.is_some_and(|focus| focus.is::<gtk::Editable>())
}

fn classed(row: Row, class: &str) -> Row {
    row.add_css_class(class);
    row
}

fn parts(row: &Row) -> Option<[gtk::Box; 2]> {
    let column = row.child().and_downcast::<gtk::Box>()?;
    let line = column.first_child().and_downcast::<gtk::Box>()?;
    Some([column, line])
}

fn instead(row: &Row, widget: &impl IsA<gtk::Widget>) {
    if let Some([column, line]) = parts(row) {
        line.set_visible(false);
        column.append(widget);
    }
}

fn boxed(row: &Row) -> gtk::Label {
    let words = label("", "choice");
    words.set_wrap(false);
    words.set_ellipsize(pango::EllipsizeMode::End);
    words.set_hexpand(true);
    let list = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
    list.add_css_class("list");
    list.append(&words);
    list.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
    beside(row, &list);
    words
}

fn beside(row: &Row, widget: &impl IsA<gtk::Widget>) {
    let end = parts(row).and_then(|[_, line]| line.last_child());
    if let Some(control) = end.and_downcast::<gtk::Box>() {
        control.append(widget);
    }
}

fn worded(row: Row) -> Row {
    let end = parts(&row).and_then(|[_, line]| line.last_child());
    if let Some(word) = end.and_then(|end| end.first_child()) {
        word.set_css_classes(&["word"]);
    }
    row
}

fn marked(row: &Row) -> Mark {
    let mark = Mark::new(Status::NotRun);
    let sign = mark.widget();
    sign.set_valign(gtk::Align::Start);
    sign.update_state(&[State::Hidden(true)]);
    if let Some(word) = sign.last_child() {
        word.set_visible(false);
    }
    if let Some([_, line]) = parts(row) {
        line.prepend(sign);
    }
    mark
}

fn found(row: &Row) -> gtk::Label {
    let word = label("", "word");
    word.set_wrap(false);
    word.update_state(&[State::Hidden(true)]);
    beside(row, &word);
    if let Some(control) = word.parent() {
        control.set_valign(gtk::Align::Start);
    }
    word
}

fn spoken(status: Status) -> String {
    let word = match status {
        Status::Pass | Status::Warn => "Done",
        Status::Running => "Running",
        Status::NotRun => "Not yet",
        Status::Fail => "Failed",
    };
    t(word, &[])
}

fn valued(row: &Row, opens: bool) -> gtk::Label {
    let words = label("", "value");
    words.set_max_width_chars(1);
    words.set_hexpand(true);
    let side = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
    side.add_css_class("side");
    side.append(&words);
    if opens {
        side.append(&gtk::Image::from_icon_name("pan-end-symbolic"));
    }
    beside(row, &side);
    words
}

fn entry(entry: &Entry, heard: &Heard) -> (Row, Takes, Option<gtk::Label>) {
    let (field, tell) = (entry.field, heard.clone());
    match entry.kind {
        Kind::Pick => {
            let row = Row::button(&entry.label, "").on_change(move |_| tell(Did::Open(field)));
            let words = boxed(&row);
            (row, Takes::Pick(field), Some(words))
        }
        Kind::Switch => {
            let row = Row::toggle(&entry.label, false).on_change(move |value| {
                let value = if value == "yes" { YES } else { "" };
                tell(Did::Write(field, value.to_string()));
            });
            (row, Takes::Flip, None)
        }
        Kind::Text => {
            let row = Row::text(&entry.label, "").hint("");
            (row, Takes::Write(field), None)
        }
        Kind::Secret => (Row::password(&entry.label), Takes::Write(field), None),
    }
}

fn listens(row: &Row, field: Field, heard: &Heard) {
    let Some(editable) = field_in(row.upcast_ref()) else {
        return;
    };
    let live = Rc::new(Cell::new(false));
    let (tell, writes) = (heard.clone(), live.clone());
    let wrote = move |text: &str| {
        if writes.get() {
            tell(Did::Write(field, text.to_string()));
        }
    };
    let secret = row.secret();
    let hidden = secret.is_some();
    match secret {
        Some(secret) => secret.on_change(wrote),
        None => {
            editable.connect_changed(move |editable| wrote(&editable.text()));
        }
    }
    let tell = heard.clone();
    let focus = gtk::EventControllerFocus::new();
    let enters = live.clone();
    focus.connect_enter(move |_| enters.set(true));
    let (row, weak) = (row.downgrade(), editable.downgrade());
    focus.connect_leave(move |_| {
        live.set(false);
        let (Some(row), Some(editable)) = (row.upgrade(), weak.upgrade()) else {
            return;
        };
        let text = editable.text().to_string();
        if !hidden && text != row.value() {
            row.set(&text);
        }
        tell(Did::Left);
    });
    editable.add_controller(focus);
}

impl Line {
    pub fn new(id: Id, item: &Item, heard: &Heard) -> Line {
        let press = |button: &Button| {
            let (act, tell) = (button.act.clone(), heard.clone());
            let row = Row::button(&button.label, "");
            (
                row.on_change(move |_| tell(Did::Act(act.clone()))),
                Takes::Press,
            )
        };
        let still = |row: Row, class: &str| (classed(row, class), Takes::Nothing);
        let (mut own, mut mark) = (None, None);
        let (row, takes) = match item {
            Item::Heading(text, Some(button)) => {
                let (act, tell) = (button.act.clone(), heard.clone());
                let row = Row::button(text, &button.label);
                (
                    row.on_change(move |_| tell(Did::Act(act.clone()))),
                    Takes::Press,
                )
            }
            Item::Heading(text, None) | Item::Words(text) => still(Row::note(text, ""), "quiet"),
            Item::Loud(text) | Item::Mark(_, text) => still(Row::note(text, ""), "said"),
            Item::Refused(name, _) => still(Row::note(name, ""), "refused"),
            Item::Fact(label, _) => {
                let row = Row::note(label, "");
                own = Some(valued(&row, false));
                still(row, "fact")
            }
            Item::Group(group) => {
                let row = Row::note(&group.title, "");
                mark = Some(marked(&row));
                own = Some(found(&row));
                still(row, "group")
            }
            Item::Key(key) => {
                let row = Row::note(&tile::spelled(key), "");
                instead(&row, &tile::key(key));
                still(row, "tile")
            }
            Item::Erased(erased, name, about) => {
                let row = Row::note(&erased.words, "").help(&tile::gone(erased));
                instead(&row, &tile::erased(erased, name, about));
                still(row, "tile")
            }
            Item::Disk(button, _) => {
                let (row, takes) = press(button);
                (worded(row), takes)
            }
            Item::Button(button) => press(button),
            Item::Answer(button) => {
                let (row, takes) = press(button);
                own = Some(valued(&row, true));
                (classed(row, "fact"), takes)
            }
            Item::Entry(one, _) => {
                let (row, takes, words) = entry(one, heard);
                own = words;
                (row, takes)
            }
        };
        if let Takes::Write(field) = takes {
            listens(&row, field, heard);
        }
        Line {
            id,
            row,
            takes,
            shown: RefCell::default(),
            own,
            mark,
        }
    }

    pub fn update(&self, item: &Item, desk: &Desk) {
        if let (Item::Entry(entry, _), false) = (item, self.editing()) {
            self.refill(entry, desk);
        }
        if self.shown.borrow().as_ref() == Some(item) {
            return;
        }
        match item {
            Item::Mark(status, _) => self.row.status(Some(*status)),
            Item::Refused(_, about) => {
                self.row.clone().help(about);
            }
            Item::Fact(_, value) => self.value(value),
            Item::Group(group) => self.group(group),
            Item::Disk(button, about) => {
                let picked = button.chosen == Some(true);
                match picked {
                    true => self.row.add_css_class("picked"),
                    false => self.row.remove_css_class("picked"),
                }
                self.row.clone().help(about).beside(&word(picked, "Picked"));
            }
            Item::Answer(button) => self.value(&button.value),
            Item::Button(button) => {
                self.row.clone().help(&button.help);
            }
            Item::Entry(entry, said) => self.answer(entry, said.as_ref(), desk),
            _ => {}
        }
        self.shown.replace(Some(item.clone()));
    }

    fn value(&self, value: &str) {
        if let Some(words) = &self.own {
            words.set_text(value);
        }
        self.row.update_property(&[Property::Description(value)]);
    }

    fn group(&self, group: &Group) {
        match group.status {
            Status::NotRun => self.row.add_css_class("waits"),
            _ => self.row.remove_css_class("waits"),
        }
        if let Some(mark) = &self.mark {
            mark.set(group.status);
        }
        let now = Some(&group.now).filter(|now| !now.is_empty());
        match now.is_some() && group.wrong.is_empty() {
            true => self.row.add_css_class("now"),
            false => self.row.remove_css_class("now"),
        }
        let help: Vec<&str> = group.wrong.iter().chain(now).map(String::as_str).collect();
        self.row.clone().help(&help.join("\n"));
        if group.wrong.is_empty() {
            let word = spoken(group.status);
            let word = now.map_or(word.clone(), |now| format!("{word}. {now}"));
            self.row.update_property(&[Property::Description(&word)]);
            return;
        }
        if let Some(word) = &self.own {
            let found = match group.status {
                Status::Fail => Status::Fail,
                _ => Status::Warn,
            };
            word.set_text(&found.caps());
        }
    }

    fn refill(&self, entry: &Entry, desk: &Desk) {
        let text = desk.typed_in(entry.field);
        match entry.kind {
            Kind::Text if self.row.value() != text => self.row.set(text),
            Kind::Secret => self.put(text),
            _ => {}
        }
    }

    fn answer(&self, entry: &Entry, said: Option<&Said>, desk: &Desk) {
        let help = said.map_or(&entry.help, |(_, words)| words);
        self.row.clone().help(help);
        self.row.status(said.map(|(status, _)| *status));
        match (entry.kind, &self.own) {
            (Kind::Switch, _) => {
                let on = if desk.is_on(entry.field) { "yes" } else { "no" };
                self.row.set(on);
            }
            (Kind::Pick, Some(words)) => {
                words.set_text(&entry.value);
                match desk.typed_in(entry.field) {
                    "" => words.add_css_class("none"),
                    _ => words.remove_css_class("none"),
                }
                let all = format!("{}. {help}", entry.value);
                self.row.update_property(&[Property::Description(&all)]);
            }
            _ => {}
        }
        if let Some(field) = self.field() {
            field.update_property(&[Property::Description(help)]);
        }
    }

    pub fn editing(&self) -> bool {
        self.row.focus_child().is_some()
    }

    pub fn field(&self) -> Option<gtk::Editable> {
        field_in(self.row.upcast_ref()).filter(|_| matches!(self.takes, Takes::Write(_)))
    }

    pub fn typed(&self) -> Option<String> {
        let field = self.field()?;
        let secret = self.row.secret().map(|secret| secret.text());
        Some(secret.unwrap_or_else(|| field.text().to_string()))
    }

    pub fn put(&self, text: &str) {
        if self.typed().is_none_or(|typed| typed == text) {
            return;
        }
        match (self.row.secret(), self.field()) {
            (Some(secret), _) => secret.set_text(text),
            (None, Some(field)) => field.set_text(text),
            _ => {}
        }
    }

    pub fn edit(&self) -> bool {
        self.field().is_some_and(|field| field.grab_focus())
    }
}

fn word(there: bool, word: &str) -> String {
    match there {
        true => t(word, &[]),
        false => String::new(),
    }
}
