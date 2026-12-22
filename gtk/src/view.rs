use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use os_core::desk::{Page as Stage, Question};
use os_core::rows::Row as Model;
use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{gdk, glib};
use solanum_common::look::{self, Frame, Hints, Row, choose};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::access::Access;
use crate::face::{Aim, Face, Over};
use crate::line::{Did, Heard, Line, Takes, label, letter, typing};
use crate::log::Log;
use crate::over::{self, Sub};
use crate::pick::{Asked, find, picker};
use crate::sheet::{Id, Press, Sheet};
use crate::work::Told;

const TICK: Duration = Duration::from_millis(40);
const GAP: i32 = 8;
const LAST: usize = 4;

struct Open {
    over: Over,
    window: gtk::Window,
    log: Option<Log>,
    list: Option<Frame>,
}

enum Held {
    Line(Id, Option<(String, i32)>),
    Button(String),
}

type Shape = (Stage, Vec<(Id, String)>, Vec<String>);

pub struct View {
    app: gtk::Application,
    window: gtk::Window,
    face: RefCell<Face>,
    access: Access,
    title: gtk::Label,
    place: gtk::Label,
    frame: Frame,
    page: look::Page,
    notice: gtk::ListBox,
    bar: gtk::ProgressBar,
    hints: Hints,
    shape: RefCell<Option<Shape>>,
    lines: RefCell<Vec<Line>>,
    buttons: RefCell<Vec<(Press, gtk::Button)>>,
    help: RefCell<gtk::Label>,
    latest: RefCell<Option<Row>>,
    open: RefCell<Option<Open>>,
    step: Cell<Option<usize>>,
    noted: RefCell<Option<(Status, String)>>,
    quiet: Cell<bool>,
    due: Cell<bool>,
}

fn answers(question: Question) -> Vec<String> {
    let [first, second] = question.answers();
    match question {
        Question::NoKey => vec![first, second],
        Question::Stop | Question::Unkept => vec![second],
    }
}

fn named(model: &Model) -> String {
    match model {
        Model::Words(text) | Model::Mark(_, text) | Model::Key(text) => text.clone(),
        Model::Entry(entry) => entry.label.clone(),
        Model::Button(button) => button.label.clone(),
        _ => String::new(),
    }
}

fn shape(stage: Stage, sheet: &Sheet) -> Shape {
    let foot = sheet.foot.left.iter().chain(&sheet.foot.right);
    let body = sheet.body.iter();
    (
        stage,
        body.map(|(id, model)| (id.clone(), named(model))).collect(),
        foot.map(Press::label).collect(),
    )
}

fn holds(widget: &impl IsA<gtk::Widget>, focus: &gtk::Widget) -> bool {
    focus == widget.upcast_ref::<gtk::Widget>() || focus.is_ancestor(widget)
}

fn told(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(keys, word)| (keys.to_string(), t(word, &[])))
        .collect()
}

fn lent(all: &[(String, String)]) -> Vec<(&str, &str)> {
    all.iter()
        .map(|(keys, word)| (keys.as_str(), word.as_str()))
        .collect()
}

impl View {
    pub fn new(app: &gtk::Application, face: Face, access: Access) -> Rc<View> {
        let window: gtk::Window = gtk::ApplicationWindow::new(app).upcast();
        let frame = Frame::without_sidebar();
        let page = frame.page("installer", "", "");
        let notice = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .can_focus(false)
            .build();
        notice.add_css_class("rows");
        let view = View {
            app: app.clone(),
            window,
            face: RefCell::new(face),
            access,
            title: label("", "title"),
            place: label("", "help"),
            frame,
            page,
            notice,
            bar: gtk::ProgressBar::builder().show_text(true).build(),
            hints: Hints::new(),
            shape: RefCell::default(),
            lines: RefCell::default(),
            buttons: RefCell::default(),
            help: RefCell::new(label("", "help")),
            latest: RefCell::default(),
            open: RefCell::default(),
            step: Cell::new(None),
            noted: RefCell::default(),
            quiet: Cell::new(false),
            due: Cell::new(false),
        };
        view.lay();
        Rc::new(view)
    }

    fn lay(&self) {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.add_css_class("content");
        for part in [
            self.title.upcast_ref::<gtk::Widget>(),
            self.place.upcast_ref(),
            self.frame.widget().upcast_ref(),
            self.notice.upcast_ref(),
            self.bar.upcast_ref(),
            self.hints.widget().upcast_ref(),
        ] {
            column.append(part);
        }
        self.window.set_child(Some(&column));
    }

    pub fn start(self: &Rc<View>) {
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
        let weak = Rc::downgrade(self);
        self.window.connect_close_request(move |_| {
            if let Some(view) = weak.upgrade() {
                view.touch(Face::back);
            }
            glib::Propagation::Stop
        });
        self.window.present();
        self.refresh();
    }

    pub fn ends(&self) -> u8 {
        self.access.end();
        self.face.borrow().ends.unwrap_or(0)
    }

    fn touch(self: &Rc<View>, change: impl FnOnce(&mut Face)) {
        if self.quiet.get() {
            return;
        }
        change(&mut self.face.borrow_mut());
        self.soon(Duration::ZERO);
    }

    fn did(self: &Rc<View>, did: Did) {
        if self.face.borrow().over.is_some() && !matches!(did, Did::Write(..)) {
            return;
        }
        self.touch(|face| match did {
            Did::Act(act) => face.act(&act),
            Did::Write(field, text) => face.set(field, &text),
            Did::Open(field) => face.open(field, ""),
        });
    }

    fn soon(self: &Rc<View>, after: Duration) {
        if self.due.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(after, move || {
            if let Some(view) = weak.upgrade() {
                view.due.set(false);
                view.refresh();
            }
        });
    }

    pub fn told(self: &Rc<View>, told: Told) {
        self.face.borrow_mut().told(told);
        self.soon(TICK);
    }

    fn refresh(self: &Rc<View>) {
        if self.face.borrow().ends.is_some() {
            self.app.quit();
            return;
        }
        let sheet = Sheet::of(&self.face.borrow().desk);
        let now = shape(self.face.borrow().desk.page, &sheet);
        let was = self.shape.replace(Some(now.clone()));
        let turned = was.as_ref().is_none_or(|was| was.0 != now.0);
        let held = self.held();
        self.quiet.set(true);
        let built = was.as_ref() != Some(&now);
        if built {
            self.build(&sheet);
        }
        self.update(&sheet);
        self.quiet.set(false);
        self.overlay();
        self.steer(turned, held.filter(|_| built && !turned));
        self.announce(&sheet, turned);
        self.hint();
    }

    fn heard(self: &Rc<View>) -> Heard {
        let weak = Rc::downgrade(self);
        Rc::new(move |did| {
            if let Some(view) = weak.upgrade() {
                view.did(did);
            }
        })
    }

    fn build(self: &Rc<View>, sheet: &Sheet) {
        let heard = self.heard();
        self.page.clear();
        let mut lines = Vec::new();
        for (id, model) in &sheet.body {
            match model {
                Model::Heading(text) => self.page.heading(text),
                Model::Gap => self.page.heading(""),
                _ => {}
            }
            if let Some(line) = Line::new(id.clone(), model, &heard) {
                self.page.add(&line.row);
                lines.push(line);
            }
        }
        let stage = self.face.borrow().desk.page;
        let latest = (stage == Stage::Installing).then(|| {
            let row = Row::note(&t("The log's last lines", &[]), "");
            self.page.add(&row);
            row
        });
        self.latest.replace(latest);
        self.lines.replace(lines);
        self.name(&sheet.title);
        self.foot(sheet, &heard);
    }

    fn name(&self, title: &str) {
        let lines = self.lines.borrow();
        if let Some(list) = lines.first().and_then(|line| line.row.parent()) {
            list.update_property(&[Property::Label(title)]);
        }
    }

    fn foot(self: &Rc<View>, sheet: &Sheet, heard: &Heard) {
        let ends = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        let mut buttons = Vec::new();
        let foot = &sheet.foot;
        for press in &foot.left {
            buttons.push((press.clone(), self.button(press, heard)));
        }
        let between = gtk::Box::builder().hexpand(true).build();
        for press in &foot.right {
            buttons.push((press.clone(), self.button(press, heard)));
        }
        for (at, (_, button)) in buttons.iter().enumerate() {
            if at == foot.left.len() {
                ends.append(&between);
            }
            ends.append(button);
        }
        if let Some((_, last)) = buttons.last().filter(|_| foot.main) {
            last.add_css_class("main");
        }
        let help = label("", "help");
        self.page.append(&help);
        self.page.append(&ends);
        self.help.replace(help);
        self.buttons.replace(buttons);
    }

    fn button(self: &Rc<View>, press: &Press, heard: &Heard) -> gtk::Button {
        let button = gtk::Button::with_label(&press.label());
        match press {
            Press::Back => {
                let weak = Rc::downgrade(self);
                button.connect_clicked(move |_| {
                    if let Some(view) = weak.upgrade() {
                        view.touch(Face::back);
                    }
                });
            }
            Press::Act(one) => {
                let (act, tell) = (one.act.clone(), heard.clone());
                button.connect_clicked(move |_| tell(Did::Act(act.clone())));
            }
        }
        button
    }

    fn update(&self, sheet: &Sheet) {
        let face = self.face.borrow();
        let desk = &face.desk;
        self.title.set_text(&sheet.title);
        self.place.set_text(&sheet.place);
        let name = t("SolanumOS installer", &[]);
        self.window
            .set_title(Some(&format!("{name} · {}", sheet.title)));
        for line in self.lines.borrow().iter() {
            let model = sheet.body.iter().find(|(id, _)| *id == line.id);
            if let Some((_, model)) = model {
                line.update(model, desk);
            }
        }
        let foot = sheet.foot.left.iter().chain(&sheet.foot.right);
        for ((shown, button), press) in self.buttons.borrow_mut().iter_mut().zip(foot) {
            button.set_sensitive(press.on());
            button.update_property(&[Property::Description(&press.help())]);
            *shown = press.clone();
        }
        let percent = sheet.body.iter().find_map(|(_, model)| match model {
            Model::Bar(percent) => Some(*percent),
            _ => None,
        });
        self.bar.set_visible(percent.is_some());
        if let Some(percent) = percent {
            self.bar.set_fraction(percent.min(100) as f64 / 100.0);
            self.bar.set_text(Some(&format!("{percent}%")));
        }
        if let Some(latest) = self.latest.borrow().as_ref() {
            let log = &desk.progress.log;
            let last = &log[log.len().saturating_sub(LAST)..];
            latest.clone().help(&last.join("\n"));
        }
    }

    fn focused(&self) -> Option<gtk::Widget> {
        gtk::prelude::GtkWindowExt::focus(&self.window)
    }

    fn held(&self) -> Option<Held> {
        let focus = self.focused()?;
        let lines = self.lines.borrow();
        if let Some(line) = lines.iter().find(|line| holds(&line.row, &focus)) {
            let field = line.field().filter(|_| line.editing());
            let typed = field.map(|field| (field.text().to_string(), field.position()));
            return Some(Held::Line(line.id.clone(), typed));
        }
        let buttons = self.buttons.borrow();
        let button = buttons.iter().find(|(_, button)| holds(button, &focus));
        button.map(|(press, _)| Held::Button(press.label()))
    }

    fn steer(self: &Rc<View>, turned: bool, held: Option<Held>) {
        let aim = self.face.borrow_mut().aim.take();
        if aim.is_none() && !turned && held.is_none() {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(view) = weak.upgrade() {
                view.arrive(aim, held);
            }
        });
    }

    fn arrive(&self, aim: Option<Aim>, held: Option<Held>) {
        let lines = self.lines.borrow();
        let buttons = self.buttons.borrow();
        let line = |id: &Id| lines.iter().find(|line| line.id == *id);
        match (aim, held) {
            (Some(Aim::Act(act)), _) => {
                let goal = buttons.iter().find(|(press, _)| match press {
                    Press::Act(button) => button.act == act && press.on(),
                    Press::Back => false,
                });
                if let Some((_, button)) = goal {
                    button.grab_focus();
                }
            }
            (Some(Aim::Begin(field)), _) => {
                let wanted = field.and_then(|field| line(&Id::Field(field)));
                let control = |line: &&Line| line.takes != Takes::Nothing;
                if let Some(line) = wanted.or_else(|| lines.iter().find(control)) {
                    line.row.grab_focus();
                    line.edit();
                }
            }
            (None, Some(Held::Line(id, typed))) => {
                let Some(line) = line(&id) else { return };
                line.row.grab_focus();
                if let (Some((text, at)), Some(field)) = (typed, line.field()) {
                    line.edit();
                    field.set_text(&text);
                    field.set_position(at);
                }
            }
            (None, Some(Held::Button(name))) => {
                let same = buttons.iter().find(|(press, _)| press.label() == name);
                if let Some((_, button)) = same {
                    button.grab_focus();
                }
            }
            (None, None) => {}
        }
    }

    fn announce(&self, sheet: &Sheet, turned: bool) {
        let face = self.face.borrow();
        let mut said = Vec::new();
        if turned {
            said.push(sheet.opening());
        }
        let note = face.desk.note.clone();
        if *self.noted.borrow() != note {
            self.notice.remove_all();
            if let Some((status, text)) = &note {
                let row = Row::note(text, "");
                row.status(Some(*status));
                self.notice.append(&row);
                said.push(text.clone());
            }
            self.noted.replace(note);
        }
        self.notice.set_visible(self.noted.borrow().is_some());
        let progress = &face.desk.progress;
        let installing = face.desk.page == Stage::Installing;
        let step = progress.running().filter(|_| installing);
        let went = self.step.replace(step) != step;
        if let Some(at) = step.filter(|_| went) {
            let all = progress.marks.len();
            let title = &progress.marks[at].title;
            said.push(t("Step %d of %d: %s", &[&(at + 1), &all, title]));
            self.follow(at);
        }
        if !said.is_empty() {
            let how = gtk::AccessibleAnnouncementPriority::Medium;
            self.window.announce(&said.join(". "), how);
        }
    }

    fn follow(&self, step: usize) {
        let on_a_step = match self.held() {
            Some(Held::Line(id, _)) => matches!(id, Id::Mark(_)),
            Some(Held::Button(_)) => false,
            None => true,
        };
        let lines = self.lines.borrow();
        let line = lines.iter().find(|line| line.id == Id::Mark(step));
        if let Some(line) = line.filter(|_| on_a_step) {
            line.row.grab_focus();
        }
    }

    fn hint(&self) {
        let focus = self.focused();
        let on = |widget: &gtk::Widget| focus.as_ref().is_some_and(|focus| holds(widget, focus));
        let lines = self.lines.borrow();
        let line = lines.iter().find(|line| on(line.row.upcast_ref()));
        let buttons = self.buttons.borrow();
        let button = buttons.iter().find(|(_, button)| on(button.upcast_ref()));
        let off = buttons.iter().find(|(press, _)| !press.on());
        let help = off.or(button).map(|(press, _)| press.help());
        let help = help.unwrap_or_default();
        let shown = self.help.borrow();
        shown.set_text(&help);
        shown.set_visible(!help.is_empty());
        let editing = line.is_some_and(Line::editing);
        let mut always = vec![
            ("F2", "screen reader"),
            ("F3", "larger text"),
            ("Tab", "next"),
        ];
        always.extend(self.leaves().filter(|_| !editing).map(|word| ("Esc", word)));
        self.hints.tell(&[], &lent(&told(&always)));
    }

    fn leaves(&self) -> Option<&'static str> {
        let face = self.face.borrow();
        match face.desk.page {
            Stage::Installing if face.desk.progress.stopping => None,
            Stage::Installing => Some("stop"),
            Stage::Welcome if face.leaves() => Some("leave"),
            Stage::Welcome | Stage::Done | Stage::Stopped => None,
            _ => Some("go back"),
        }
    }
}

impl View {
    fn eased(self: &Rc<View>, window: &gtk::Window) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            glib::Propagation::from(weak.upgrade().is_some_and(|view| view.ease(key)))
        });
        window.add_controller(keys);
    }

    fn ease(self: &Rc<View>, key: gdk::Key) -> bool {
        match key {
            gdk::Key::F2 => self.reader(),
            gdk::Key::F3 => self.access.enlarge(),
            _ => return false,
        }
        true
    }

    fn pressed(self: &Rc<View>, key: gdk::Key, held: gdk::ModifierType) -> bool {
        self.ease(key) || self.typed(key, held)
    }

    fn typed(self: &Rc<View>, key: gdk::Key, held: gdk::ModifierType) -> bool {
        let focus = self.focused();
        let Some(letter) = letter(key, held) else {
            return false;
        };
        if typing(focus.as_ref()) {
            return false;
        }
        if let Some(open) = self.open.borrow().as_ref() {
            if let Some(list) = &open.list {
                find(list, &letter.to_string());
            }
            return true;
        }
        let lines = self.lines.borrow();
        let on = |line: &&Line| focus.as_ref().is_some_and(|focus| holds(&line.row, focus));
        let line = lines.iter().find(on);
        match line.map(|line| line.takes) {
            Some(Takes::Write(_)) => {
                if let Some((line, field)) = line.and_then(|line| Some((line, line.field()?))) {
                    line.edit();
                    field.set_text(&letter.to_string());
                    field.set_position(-1);
                }
            }
            Some(Takes::Pick(field)) => {
                self.touch(|face| face.open(field, &letter.to_string()));
            }
            _ => {}
        }
        true
    }

    fn reader(self: &Rc<View>) {
        if let Err(why) = self.access.read_aloud() {
            self.touch(|face| face.desk.note = Some((Status::Warn, why)));
        }
    }

    fn overlay(self: &Rc<View>) {
        let wanted = self.face.borrow().over.clone();
        let same = self.open.borrow().as_ref().map(|open| &open.over) == wanted.as_ref();
        if !same {
            let before = self.open.take();
            if let Some(before) = before {
                self.quiet.set(true);
                before.window.close();
                self.quiet.set(false);
            }
            let open = wanted.and_then(|over| self.opened(over));
            if let Some(open) = &open {
                self.eased(&open.window);
            }
            self.open.replace(open);
        }
        let mut open = self.open.borrow_mut();
        if let Some(log) = open.as_mut().and_then(|open| open.log.as_mut()) {
            log.show(&self.face.borrow().desk.progress.log);
        }
    }

    fn opened(self: &Rc<View>, over: Over) -> Option<Open> {
        let (mut log, mut list) = (None, None);
        let window = match &over {
            Over::Ask(question) => self.ask(*question)?,
            Over::Pick(field, typed) => {
                let sub = self.picker(Id::Field(*field), typed);
                list = Some(sub.frame);
                sub.window
            }
            Over::Sticks(_, found) => self.sticks(found.iter().map(|stick| stick.name.as_str()))?,
            Over::Code(squares) => {
                let sub = Sub::new(&self.window, &t("Your recovery key as a QR code", &[]));
                let back = over::back(&sub.window);
                sub.page.append(&over::code(squares.clone()));
                sub.page.append(&back);
                self.shown(&sub.window);
                back.grab_focus();
                sub.window
            }
            Over::Log => {
                let (window, shown) = over::log(&self.window);
                self.shown(&window);
                shown.text.grab_focus();
                log = Some(shown);
                window
            }
        };
        Some(Open {
            over,
            window,
            log,
            list,
        })
    }

    fn shown(self: &Rc<View>, window: &gtk::Window) {
        let weak = Rc::downgrade(self);
        window.connect_close_request(move |_| {
            if let Some(view) = weak.upgrade() {
                view.touch(Face::dismissed);
            }
            glib::Propagation::Proceed
        });
        window.present();
    }

    fn picker(self: &Rc<View>, id: Id, typed: &str) -> Sub {
        let title = {
            let lines = self.lines.borrow();
            let line = lines.iter().find(|line| line.id == id);
            line.map(|line| line.row.label()).unwrap_or_default()
        };
        let face = self.face.borrow();
        let now = match &id {
            Id::Field(field) => face.desk.typed_in(*field).to_string(),
            _ => String::new(),
        };
        let asked = Asked {
            title: &title,
            items: face.items(),
            now: &now,
            typed,
        };
        let weak = Rc::downgrade(self);
        let sub = picker(&self.window, asked, move |id| {
            if let Some(view) = weak.upgrade() {
                view.touch(|face| face.picked(id));
            }
        });
        drop(face);
        self.shown(&sub.window);
        sub
    }

    fn sticks<'a>(self: &Rc<View>, names: impl Iterator<Item = &'a str>) -> Option<gtk::Window> {
        let names: Vec<&str> = names.collect();
        let weak = Rc::downgrade(self);
        choose(
            &self.window,
            &t("Which USB stick?", &[]),
            &names,
            move |at| {
                if let Some(view) = weak.upgrade() {
                    view.touch(|face| {
                        let items = face.items();
                        match at.and_then(|at| items.get(at)) {
                            Some(item) => face.picked(&item.id),
                            None => face.dismissed(),
                        }
                    });
                }
            },
        );
        self.question()
    }

    fn ask(self: &Rc<View>, question: Question) -> Option<gtk::Window> {
        let words = format!("{}\n{}", question.title(), question.words());
        let answers = answers(question);
        let last = answers.len() - 1;
        let answers: Vec<&str> = answers.iter().map(String::as_str).collect();
        let weak = Rc::downgrade(self);
        choose(&self.window, &words, &answers, move |at| {
            if let Some(view) = weak.upgrade() {
                view.touch(|face| match at {
                    Some(at) => face.answered(question, at == last),
                    None => face.dismissed(),
                });
            }
        });
        self.question()
    }

    fn question(&self) -> Option<gtk::Window> {
        let ours = |window: &gtk::Window| window.transient_for().as_ref() == Some(&self.window);
        gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
            .find(|window| ours(window) && window.is_visible())
    }
}
