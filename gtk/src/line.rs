use std::rc::Rc;

use os_core::answers::Field;
use os_core::desk::{Desk, YES};
use os_core::rows::{Act, Button, Entry, Kind, Row as Model};
use solanum_common::look::Row;
use solanum_common::look::gtk;
use solanum_common::look::gtk::gdk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::sheet::Id;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Did {
    Act(Act),
    Write(Field, String),
    Open(Field),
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
}

pub fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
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

fn entry_row(entry: &Entry, heard: &Heard) -> (Row, Takes) {
    let (field, tell) = (entry.field, heard.clone());
    match entry.kind {
        Kind::Pick => {
            let row = Row::button(&entry.label, "");
            (
                row.on_change(move |_| tell(Did::Open(field))),
                Takes::Pick(field),
            )
        }
        Kind::Switch => {
            let row = Row::toggle(&entry.label, false).on_change(move |value| {
                let value = if value == "yes" { YES } else { "" };
                tell(Did::Write(field, value.to_string()));
            });
            (row, Takes::Flip)
        }
        Kind::Text | Kind::Secret => {
            let row = match entry.kind {
                Kind::Secret => Row::password(&entry.label),
                _ => Row::text(&entry.label, ""),
            };
            let row = row.on_change(move |text| tell(Did::Write(field, text.to_string())));
            (row, Takes::Write(field))
        }
    }
}

fn keep_on_leave(row: &Row, field: Field, secret: bool, heard: &Heard) {
    let Some(editable) = field_in(row.upcast_ref()) else {
        return;
    };
    let focus = gtk::EventControllerFocus::new();
    let (row, tell) = (row.downgrade(), heard.clone());
    let weak = editable.downgrade();
    focus.connect_leave(move |_| {
        let (Some(row), Some(editable)) = (row.upgrade(), weak.upgrade()) else {
            return;
        };
        let text = editable.text().to_string();
        if text == row.value() {
            return;
        }
        if !secret {
            row.set(&text);
        }
        tell(Did::Write(field, text));
    });
    editable.add_controller(focus);
}

impl Line {
    pub fn new(id: Id, model: &Model, heard: &Heard) -> Option<Line> {
        let (row, takes) = match model {
            Model::Gap | Model::Heading(_) | Model::Bar(_) => return None,
            Model::Words(text) | Model::Mark(_, text) => (Row::note(text, ""), Takes::Nothing),
            Model::Key(text) => (Row::note(&t("Recovery key", &[]), text), Takes::Nothing),
            Model::Entry(entry) => entry_row(entry, heard),
            Model::Button(button) => {
                let (act, tell) = (button.act.clone(), heard.clone());
                let row = Row::button(&button.label, "");
                (
                    row.on_change(move |_| tell(Did::Act(act.clone()))),
                    Takes::Press,
                )
            }
        };
        if let (Takes::Write(field), Model::Entry(entry)) = (takes, model) {
            keep_on_leave(&row, field, entry.kind == Kind::Secret, heard);
        }
        Some(Line { id, row, takes })
    }

    pub fn update(&self, model: &Model, desk: &Desk) {
        match model {
            Model::Mark(status, _) => self.row.status(Some(*status)),
            Model::Key(text) => self.row.set(text),
            Model::Entry(entry) => self.answer(entry, desk),
            Model::Button(button) => self.press(button),
            _ => {}
        }
    }

    fn answer(&self, entry: &Entry, desk: &Desk) {
        self.row.clone().help(&entry.help);
        match entry.kind {
            Kind::Pick => self.row.beside(&entry.value),
            Kind::Switch => self
                .row
                .set(if desk.is_on(entry.field) { "yes" } else { "no" }),
            Kind::Secret => {
                let typed = !desk.typed_in(entry.field).is_empty();
                let word = if typed {
                    t("Typed", &[])
                } else {
                    String::new()
                };
                self.row.clone().tag(&word);
            }
            Kind::Text => {
                let text = desk.typed_in(entry.field);
                if !self.editing() && self.row.value() != text {
                    self.row.set(text);
                }
            }
        }
    }

    fn press(&self, button: &Button) {
        let picked = button.chosen == Some(true);
        let word = if picked {
            t("Picked", &[])
        } else {
            String::new()
        };
        self.row.clone().help(&button.help).tag(&word);
        self.row.beside(&button.value);
        self.row.set_sensitive(button.off.is_none());
    }

    pub fn editing(&self) -> bool {
        self.row.focus_child().is_some()
    }

    pub fn field(&self) -> Option<gtk::Editable> {
        field_in(self.row.upcast_ref()).filter(|_| matches!(self.takes, Takes::Write(_)))
    }

    pub fn edit(&self) {
        if let Some(field) = self.field() {
            field.grab_focus();
        }
    }
}
