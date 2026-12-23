use std::rc::Rc;

use os_core::choices::Choice;
use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, glib, pango};
use solanum_common::look::{self, Slide, Stops};
use solanum_common::words::t;

use crate::line::{letter, typing};
use crate::over;
use crate::pane::label;

const GAP: i32 = 16;

pub struct Asked<'a> {
    pub title: &'a str,
    pub items: Vec<Choice>,
    pub now: &'a str,
    pub typed: &'a str,
}

struct List {
    items: Vec<Choice>,
    now: Option<usize>,
    rows: gtk::ListBox,
    search: gtk::SearchEntry,
    slide: Slide,
    none: gtk::Label,
}

#[derive(Clone)]
pub struct Picker {
    pub window: gtk::Window,
    list: Rc<List>,
}

fn row(item: &Choice, now: bool) -> gtk::ListBoxRow {
    let name = label(&item.label, "choice");
    name.set_wrap(false);
    name.set_ellipsize(pango::EllipsizeMode::End);
    name.set_hexpand(true);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
    line.append(&name);
    let row = gtk::ListBoxRow::builder().child(&line).build();
    let mut said = item.label.clone();
    if now {
        let picked = t("Picked", &[]);
        line.append(&label(&picked, "word"));
        said = format!("{said}. {picked}");
    }
    row.update_property(&[Property::Label(&said)]);
    row
}

fn stops(slide: &Slide, rows: &gtk::ListBox) -> Stops {
    let all = (0..).map_while(|at| rows.row_at_index(at));
    let there = all.filter(|row| row.is_child_visible());
    let held = rows.focus_child().and_then(|row| slide.span(&row));
    let at = there.filter_map(|row| Some(slide.span(&row)?.0)).collect();
    Stops { at, held }
}

impl List {
    fn first(&self) -> Option<gtk::ListBoxRow> {
        let mut all = (0..).map_while(|at| self.rows.row_at_index(at));
        all.find(|row| row.is_child_visible())
    }

    fn sift(&self) {
        self.rows.invalidate_filter();
        self.slide.to(0.0);
        let typed = self.search.text();
        let found = self.items.iter().find(|item| item.found(&typed));
        let nothing = t("Nothing matches %s", &[&typed]);
        self.rows.unselect_all();
        if !typed.is_empty() {
            self.rows.select_row(self.first().as_ref());
            let first = found.map_or(nothing.as_str(), |item| item.label.as_str());
            let how = gtk::AccessibleAnnouncementPriority::High;
            self.search.announce(first, how);
        }
        self.none.set_text(&nothing);
        self.none.set_visible(found.is_none());
        self.slide.widget().set_visible(found.is_some());
    }

    fn enter(&self) -> bool {
        let typed = !self.search.text().is_empty();
        let now = self.now.and_then(|at| self.rows.row_at_index(at as i32));
        let row = now.filter(|_| !typed).or_else(|| self.first());
        self.rows.unselect_all();
        row.is_some_and(|row| {
            let there = row.grab_focus();
            if let Some(span) = self.slide.span(&row) {
                self.slide.centre(span);
            }
            there
        })
    }
}

impl Picker {
    pub fn new(parent: &gtk::Window, asked: Asked, picked: impl Fn(&str) + 'static) -> Picker {
        let window = over::window(parent, asked.title);
        let rows = gtk::ListBox::new();
        rows.add_css_class("choices");
        rows.update_property(&[Property::Label(asked.title)]);
        let now = asked.items.iter().position(|item| item.id == asked.now);
        for (at, item) in asked.items.iter().enumerate() {
            rows.append(&row(item, now == Some(at)));
        }
        let search = look::search();
        search.set_search_delay(0);
        search.add_css_class("field");
        let slide = Slide::new(&rows);
        let shown = rows.downgrade();
        slide.stop_at(move |slide| {
            let shown = shown.upgrade();
            shown.map_or_else(Stops::default, |rows| stops(slide, &rows))
        });
        let none = label("", "rest");
        none.set_visible(false);
        none.set_vexpand(true);
        none.set_valign(gtk::Align::Start);
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        whole.append(&label(asked.title, "question"));
        whole.append(&search);
        whole.append(slide.widget());
        whole.append(&none);
        whole.append(&over::back(&window));
        window.set_child(Some(&whole));
        let list = Rc::new(List {
            items: asked.items,
            now,
            rows,
            search,
            slide,
            none,
        });
        let picker = Picker { window, list };
        picker.wire(picked);
        if !asked.typed.is_empty() {
            picker.list.search.set_text(asked.typed);
        }
        picker
    }

    fn wire(&self, picked: impl Fn(&str) + 'static) {
        let weak = Rc::downgrade(&self.list);
        self.list.rows.set_filter_func(move |row| {
            let list = weak.upgrade();
            let at = usize::try_from(row.index()).ok();
            list.zip(at).is_none_or(|(list, at)| {
                let item = list.items.get(at);
                item.is_none_or(|item| item.found(&list.search.text()))
            })
        });
        let weak = Rc::downgrade(&self.list);
        self.list.rows.connect_row_activated(move |_, row| {
            let list = weak.upgrade();
            let at = usize::try_from(row.index()).ok();
            let item = list
                .as_ref()
                .zip(at)
                .and_then(|(list, at)| list.items.get(at));
            if let Some(item) = item {
                picked(&item.id);
            }
        });
        let weak = Rc::downgrade(&self.list);
        self.list.search.connect_search_changed(move |_| {
            if let Some(list) = weak.upgrade() {
                list.sift();
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = (self.window.downgrade(), Rc::downgrade(&self.list));
        keys.connect_key_pressed(move |keys, key, _, held| {
            let there = weak.0.upgrade().zip(weak.1.upgrade());
            let pressed = there.is_some_and(|(window, list)| {
                let came = keys.current_event().and_then(|event| event.surface());
                let own = came == window.surface();
                Picker { window, list }.pressed(key, held, own)
            });
            glib::Propagation::from(pressed)
        });
        self.window.add_controller(keys);
    }

    pub fn begin(&self) {
        let list = Rc::downgrade(&self.list);
        glib::idle_add_local_once(move || {
            if let Some(list) = list.upgrade() {
                match list.search.text().is_empty() {
                    true => {
                        list.enter();
                    }
                    false => {
                        list.sift();
                        list.search.grab_focus();
                        list.search.set_position(-1);
                    }
                }
            }
        });
    }

    pub fn find(&self, letter: char) {
        let search = &self.list.search;
        search.set_text(&format!("{}{letter}", search.text()));
        search.grab_focus();
        search.set_position(-1);
    }

    fn pressed(&self, key: gdk::Key, held: gdk::ModifierType, own: bool) -> bool {
        let focus = gtk::prelude::GtkWindowExt::focus(&self.window);
        let typing = typing(focus.as_ref());
        match key {
            gdk::Key::Escape => self.window.close(),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter if typing => {
                self.list.sift();
                match self.list.first() {
                    Some(row) if !self.list.search.text().is_empty() => {
                        row.activate();
                    }
                    _ => {
                        self.list.enter();
                    }
                }
            }
            gdk::Key::Down | gdk::Key::KP_Down if typing => {
                self.list.enter();
            }
            _ if typing && own => return false,
            _ => {
                let Some(letter) = letter(key, held) else {
                    return false;
                };
                self.find(letter);
            }
        }
        true
    }
}
