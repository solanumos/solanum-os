use std::rc::Rc;
use std::time::Duration;

use os_core::answers::Field;
use os_core::desk::Page as Stage;
use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, glib};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::access;
use crate::board::Cap;
use crate::face::{Aim, Face};
use crate::keys::Aid;
use crate::line::{Line, Takes, letter, typing};
use crate::sheet::Id;
use crate::view::View;

const SOON: Duration = Duration::from_secs(5);
const FRAME: Duration = Duration::from_millis(20);
const LOOKS: u32 = 5;
const TRIES: u32 = 150;

type Hint = (&'static str, String);

pub enum Held {
    Line(Id, Option<(String, i32)>),
    Button(String),
}

enum Stop {
    Line(usize),
    Button(gtk::Button),
}

fn holds(widget: &impl IsA<gtk::Widget>, focus: &gtk::Widget) -> bool {
    focus == widget.upcast_ref::<gtk::Widget>() || focus.is_ancestor(widget)
}

fn entering(key: gdk::Key) -> bool {
    matches!(
        key,
        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
    )
}

fn hint(keys: &'static str, word: &str) -> Hint {
    (keys, t(word, &[]))
}

fn write(field: &gtk::Editable, letter: char) {
    field.delete_selection();
    let mut at = field.position();
    field.insert_text(&letter.to_string(), &mut at);
    field.set_position(at);
}

fn rub(field: &gtk::Editable) {
    let at = field.position();
    match field.selection_bounds() {
        Some(_) => field.delete_selection(),
        None if at > 0 => field.delete_text(at - 1, at),
        None => {}
    }
}

impl View {
    pub fn focused(&self) -> Option<gtk::Widget> {
        gtk::prelude::GtkWindowExt::focus(&self.window)
    }

    pub fn held(&self) -> Option<Held> {
        let focus = self.focused()?;
        let lines = self.lines.borrow();
        if let Some(line) = lines.iter().find(|line| holds(&line.row, &focus)) {
            let field = line.field().filter(|_| line.editing());
            let typed = line.typed().zip(field.map(|field| field.position()));
            return Some(Held::Line(line.id.clone(), typed));
        }
        let buttons = self.foot.buttons.borrow();
        let button = buttons.iter().find(|(_, button)| holds(button, &focus));
        button.map(|(press, _)| Held::Button(press.label()))
    }

    pub fn steer(self: &Rc<View>, turned: bool, held: Option<Held>) {
        let aim = self.face.borrow_mut().aim.take();
        let aim = aim.filter(|aim| self.along.get() || !matches!(aim, Aim::Group(_)));
        if aim.is_none() && !turned && held.is_none() {
            return;
        }
        let starts = !self.begun.replace(true);
        if !starts {
            self.arrive(aim.as_ref(), held.as_ref());
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            let lost = |view: &Rc<View>| starts || view.held().is_none();
            if let Some(view) = weak.upgrade().filter(lost) {
                view.arrive(aim.as_ref(), held.as_ref());
            }
        });
        self.follow(LOOKS);
    }

    fn follow(self: &Rc<View>, looks: u32) {
        self.look(looks, TRIES);
    }

    fn look(self: &Rc<View>, looks: u32, tries: u32) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(FRAME, move || {
            let going = looks > 0 && tries > 0;
            if let Some(view) = weak.upgrade().filter(|_| going) {
                let saw = view.sight();
                view.look(looks - u32::from(saw), tries - 1);
            }
        });
    }

    fn begins_with_a_tile(&self) -> bool {
        let lines = self.lines.borrow();
        let mut tiles = lines.iter();
        tiles.any(|line| matches!(line.id, Id::Key | Id::Erased))
    }

    fn sight(&self) -> bool {
        let Some(row) = self.on_line(|line| Some(line.row.clone())) else {
            return self.focused().is_some();
        };
        let around = row.ancestor(gtk::Viewport::static_type());
        let around = around.and_downcast::<gtk::Viewport>();
        let along = around.as_ref().and_then(|around| around.vadjustment());
        let page = around.and_then(|around| around.child());
        let Some((along, page)) = along.zip(page).filter(|_| row.height() > 0) else {
            return false;
        };
        let spans = row.compute_bounds(&page).zip(page.compute_bounds(&page));
        if let Some((own, whole)) = spans {
            let top = f64::from(own.y() - whole.y());
            let end = top + f64::from(own.height());
            let from = match self.begins_with_a_tile() {
                true => 0.0,
                false => along.value(),
            };
            let goal = from.max(end - along.page_size()).min(top);
            if (goal - along.value()).abs() >= 1.0 {
                along.set_value(goal);
            }
        }
        true
    }

    fn reach(&self, line: &Line) {
        self.frame.go(&line.row);
        line.edit();
    }

    fn arrive(&self, aim: Option<&Aim>, held: Option<&Held>) {
        let lines = self.lines.borrow();
        let find = |id: &Id| lines.iter().position(|line| line.id == *id);
        let takes = |line: &&Line| line.takes != Takes::Nothing;
        match (aim, held) {
            (Some(Aim::Next), _) => self.main(),
            (Some(Aim::On(id)), _) => match find(id) {
                Some(at) => self.reach(&lines[at]),
                None => self.first(&lines),
            },
            (Some(Aim::After(id)), _) => {
                let from = find(id).map_or(0, |at| at + 1);
                match lines[from..].iter().find(takes) {
                    Some(line) => self.reach(line),
                    None => self.main(),
                }
            }
            (Some(Aim::First), _) => self.first(&lines),
            (Some(Aim::Group(at)), _) => {
                if let Some(at) = find(&Id::Group(*at)) {
                    self.reach(&lines[at]);
                }
            }
            (None, Some(Held::Line(id, typed))) => {
                let Some(at) = find(id) else {
                    return self.first(&lines);
                };
                self.reach(&lines[at]);
                if let (Some((text, place)), Some(field)) = (typed, lines[at].field()) {
                    lines[at].put(text);
                    field.set_position(*place);
                }
            }
            (None, Some(Held::Button(name))) => {
                let buttons = self.foot.buttons.borrow();
                let same = buttons.iter().find(|(press, _)| press.label() == *name);
                if let Some((_, button)) = same {
                    button.grab_focus();
                }
            }
            (None, None) => {}
        }
    }

    pub fn on_group(&self, group: usize) -> bool {
        self.on_line(|line| (line.id == Id::Group(group)).then_some(()))
            .is_some()
    }

    fn first(&self, lines: &[Line]) {
        let takes = || lines.iter().filter(|line| line.takes != Takes::Nothing);
        let heads = |line: &&Line| matches!(line.id, Id::Heading(_));
        let writes = |line: &&Line| matches!(line.takes, Takes::Write(_));
        let drawn = self.access.wants.get().keys;
        let field = takes().filter(|_| drawn).find(writes);
        let row = field.or_else(|| takes().find(|line| !heads(line)));
        match row.or_else(|| takes().find(heads)) {
            Some(line) => self.reach(line),
            None => self.main(),
        }
    }

    fn main(&self) {
        let button = self
            .foot
            .main()
            .or_else(|| self.foot.order().into_iter().next());
        if let Some(button) = button {
            button.grab_focus();
        }
    }

    pub fn listen(self: &Rc<View>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, held| {
            let pressed = weak.upgrade().is_some_and(|view| view.pressed(key, held));
            glib::Propagation::from(pressed)
        });
        self.window.add_controller(keys);
        let weak = Rc::downgrade(self);
        self.window.connect_focus_widget_notify(move |_| {
            if let Some(view) = weak.upgrade() {
                view.hint();
            }
        });
    }

    fn pressed(self: &Rc<View>, key: gdk::Key, held: gdk::ModifierType) -> bool {
        if self.eases(key) {
            return true;
        }
        let shift = held.contains(gdk::ModifierType::SHIFT_MASK);
        let editing = typing(self.focused().as_ref());
        match key {
            gdk::Key::Escape => self.touch(Face::back),
            gdk::Key::ISO_Left_Tab => self.step(false),
            gdk::Key::Tab | gdk::Key::KP_Tab => self.step(!shift),
            gdk::Key::Down | gdk::Key::KP_Down => self.walk(true),
            gdk::Key::Up | gdk::Key::KP_Up => self.walk(false),
            gdk::Key::Left | gdk::Key::KP_Left if !editing => return self.across(false),
            gdk::Key::Right | gdk::Key::KP_Right if !editing => return self.across(true),
            _ if editing && entering(key) => self.entered(),
            _ => return self.typed(key, held),
        }
        true
    }

    pub fn eases(self: &Rc<View>, key: gdk::Key) -> bool {
        match key {
            gdk::Key::F2 => self.ease(Aid::Reader),
            gdk::Key::F3 => self.ease(Aid::Large),
            gdk::Key::F4 => self.ease(Aid::Keys),
            _ => return false,
        }
        true
    }

    pub fn ease(self: &Rc<View>, aid: Aid) {
        match aid {
            Aid::Reader => {
                let page = self.face.borrow().sheet().opening();
                match self.access.read_aloud(&page) {
                    Ok(()) => self.hears(),
                    Err(why) => self.touch(|face| face.desk.note = Some((Status::Warn, why))),
                }
            }
            Aid::Large => self.enlarge(),
            Aid::Keys => self.board.show(self.access.draw_keys()),
        }
        self.keys.mark(self.access.wants.get());
        self.touch(|_| {});
        self.follow(LOOKS);
    }

    pub fn hears(self: &Rc<View>) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(SOON, move || {
            let view = weak.upgrade();
            let Some(view) = view.filter(|view| view.access.fell_silent()) else {
                return;
            };
            let why = t("The screen reader, Orca, ended right after its start", &[]);
            access::say(why.clone());
            view.keys.mark(view.access.wants.get());
            view.touch(|face| face.desk.note = Some((Status::Warn, why)));
        });
    }

    fn entered(self: &Rc<View>) {
        let field = self.on_line(|line| match line.takes {
            Takes::Write(field) => Some(field),
            _ => None,
        });
        if let Some(field) = field {
            self.touch(|face| face.entered(field));
        }
    }

    fn on_line<T>(&self, tell: impl FnOnce(&Line) -> Option<T>) -> Option<T> {
        let focus = self.focused()?;
        let lines = self.lines.borrow();
        tell(lines.iter().find(|line| holds(&line.row, &focus))?)
    }

    fn stops(&self) -> Vec<(Stop, bool)> {
        let lines = self.lines.borrow();
        let line = |(at, line): (usize, &Line)| {
            let row = &line.row;
            let there = row.is_visible() && row.is_focusable() && row.is_sensitive();
            there.then_some((Stop::Line(at), line.takes != Takes::Nothing))
        };
        let mut stops: Vec<(Stop, bool)> = lines.iter().enumerate().filter_map(line).collect();
        let buttons = self.foot.order().into_iter();
        stops.extend(buttons.map(|button| (Stop::Button(button), true)));
        stops
    }

    fn stop(&self, stops: &[(Stop, bool)]) -> Option<usize> {
        let focus = self.focused()?;
        let lines = self.lines.borrow();
        stops.iter().position(|(stop, _)| match stop {
            Stop::Line(at) => holds(&lines[*at].row, &focus),
            Stop::Button(button) => holds(button, &focus),
        })
    }

    fn goes(&self, stop: &Stop) {
        match stop {
            Stop::Line(at) => {
                let lines = self.lines.borrow();
                self.reach(&lines[*at]);
            }
            Stop::Button(button) => {
                button.grab_focus();
            }
        }
    }

    fn step(&self, on: bool) {
        let stops = self.stops();
        let count = stops.len();
        let from = self.stop(&stops);
        let next = |by: usize| match (from, on) {
            (Some(at), true) => (at + by) % count,
            (Some(at), false) => (at + count - by) % count,
            (None, true) => by - 1,
            (None, false) => count - by,
        };
        let found = (1..=count).map(next).find(|at| stops[*at].1);
        if let Some(at) = found {
            self.goes(&stops[at].0);
        }
    }

    fn walk(&self, on: bool) {
        let stops = self.stops();
        let buttons = stops
            .iter()
            .position(|(stop, _)| matches!(stop, Stop::Button(_)));
        let first = buttons.unwrap_or(stops.len());
        let next = match (self.stop(&stops), on) {
            (None, _) => Some(0),
            (Some(at), true) if at < first => Some(at + 1),
            (Some(at), false) if at >= first => first.checked_sub(1),
            (Some(at), false) => at.checked_sub(1),
            _ => None,
        };
        if let Some((stop, _)) = next.and_then(|at| stops.get(at)) {
            self.goes(stop);
        }
    }

    fn across(&self, on: bool) -> bool {
        let Some(focus) = self.focused() else {
            return false;
        };
        let buttons = self.foot.buttons.borrow();
        let at = buttons.iter().position(|(_, button)| holds(button, &focus));
        let Some(at) = at else {
            return false;
        };
        let rest: Vec<&gtk::Button> = match on {
            true => buttons[at + 1..].iter().map(|(_, button)| button).collect(),
            false => buttons[..at]
                .iter()
                .rev()
                .map(|(_, button)| button)
                .collect(),
        };
        if let Some(button) = rest.into_iter().find(|button| button.is_sensitive()) {
            button.grab_focus();
        }
        true
    }

    fn typed(self: &Rc<View>, key: gdk::Key, held: gdk::ModifierType) -> bool {
        let Some(letter) = letter(key, held) else {
            return false;
        };
        if typing(self.focused().as_ref()) {
            return false;
        }
        self.wrote(letter);
        true
    }

    fn wrote(self: &Rc<View>, letter: char) {
        if let Some(open) = self.open.borrow().as_ref() {
            return open.find(letter);
        }
        let field = self.on_line(|line| match line.takes {
            Takes::Write(_) => {
                line.edit();
                line.field()
            }
            _ => None,
        });
        if let Some(field) = field {
            field.set_text(&letter.to_string());
            return field.set_position(-1);
        }
        let list = self.on_line(|line| match line.takes {
            Takes::Pick(field) => Some(field),
            _ => None,
        });
        if let Some(field) = list {
            self.touch(|face| face.open(field, &letter.to_string()));
        }
    }

    pub fn capped(self: &Rc<View>, cap: Cap) {
        let focus = self.focused();
        let field = focus
            .as_ref()
            .and_then(|focus| focus.downcast_ref::<gtk::Editable>());
        match (cap, field) {
            (Cap::Letter(letter), Some(field)) => write(field, letter),
            (Cap::Letter(letter), None) if !letter.is_whitespace() => self.wrote(letter),
            (Cap::Erase, Some(field)) => rub(field),
            (Cap::Enter, Some(_)) => self.entered(),
            (Cap::Enter, None) => {
                focus.iter().for_each(|focus| {
                    focus.activate();
                });
            }
            _ => {}
        }
    }

    pub fn hint(&self) {
        let named = || self.face.borrow().desk.wrong(Stage::Review).is_none();
        let own = self.on_line(|line| {
            let does = match line.takes {
                Takes::Write(Field::Typed) if named() => {
                    return Some(vec![hint("Down", "go to the button")]);
                }
                Takes::Write(Field::Typed) => hint("Enter", "check the name"),
                Takes::Write(_) if line.editing() => hint("Enter", "go on"),
                Takes::Write(_) => hint("Enter", "type"),
                Takes::Flip => hint("Space", "on or off"),
                Takes::Nothing => return Some(vec![hint("Up Down", "move")]),
                Takes::Pick(_) | Takes::Press => hint("Enter", "choose"),
            };
            Some(vec![hint("Up Down", "move"), does])
        });
        let focus = self.focused();
        let buttons = self.foot.buttons.borrow();
        let on = |button: &gtk::Button| focus.as_ref().is_some_and(|focus| holds(button, focus));
        let button = buttons.iter().find(|(_, button)| on(button));
        let press = button.map(|(press, _)| {
            let word = ("Enter", press.label().to_lowercase());
            vec![hint("Up Down", "move"), word]
        });
        let always: Vec<Hint> = self
            .leaves()
            .map(|word| hint("Esc", word))
            .into_iter()
            .collect();
        self.keys.tell(&own.or(press).unwrap_or_default(), &always);
        let help = button.map(|(press, _)| press.aside()).unwrap_or_default();
        drop(buttons);
        self.foot.aside(help);
    }

    fn leaves(&self) -> Option<&'static str> {
        let face = self.face.borrow();
        match face.desk.page {
            Stage::Installing if face.desk.progress.stopping => None,
            Stage::Installing => Some("stop"),
            _ if face.desk.reviewing => Some("back to the review"),
            Stage::Welcome if face.leaves() => Some("leave"),
            Stage::Welcome | Stage::Done | Stage::Stopped => None,
            _ => Some("go back"),
        }
    }
}
