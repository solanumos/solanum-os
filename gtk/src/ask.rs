use std::rc::Rc;

use os_core::answers::Field;
use os_core::desk::Question;
use os_core::sticks::KEEPS;
use solanum_common::look::choose;
use solanum_common::look::gtk;
use solanum_common::look::gtk::glib;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::face::{Face, Over};
use crate::log::Log;
use crate::over;
use crate::pick::{Asked, Picker};
use crate::sheet::Id;
use crate::view::View;

pub struct Open {
    pub window: gtk::Window,
    over: Over,
    log: Option<Log>,
    list: Option<Picker>,
}

impl Open {
    pub fn find(&self, letter: char) {
        if let Some(list) = &self.list {
            list.find(letter);
        }
    }
}

fn answers(question: Question) -> Vec<String> {
    let [first, second] = question.answers();
    match question {
        Question::NoKey => vec![first, second],
        Question::Leave | Question::Stop | Question::Unkept => vec![second],
    }
}

impl View {
    pub fn overlay(self: &Rc<View>) {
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
                self.sized(&open.window);
                self.eased(&open.window);
            }
            self.open.replace(open);
        }
        let mut open = self.open.borrow_mut();
        if let Some(log) = open.as_mut().and_then(|open| open.log.as_mut()) {
            log.show(&self.face.borrow().desk.progress.log);
        }
    }

    fn eased(self: &Rc<View>, window: &gtk::Window) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            glib::Propagation::from(weak.upgrade().is_some_and(|view| view.eases(key)))
        });
        window.add_controller(keys);
    }

    fn opened(self: &Rc<View>, over: Over) -> Option<Open> {
        let (mut log, mut list) = (None, None);
        let window = match &over {
            Over::Ask(question) => self.ask(*question)?,
            Over::Pick(field, typed) => {
                let picker = self.picker(*field, typed);
                let window = picker.window.clone();
                list = Some(picker);
                window
            }
            Over::Sticks(_, found) => {
                let names: Vec<&str> = found.iter().map(|stick| stick.name.as_str()).collect();
                self.sticks(&names)?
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

    fn picker(self: &Rc<View>, field: Field, typed: &str) -> Picker {
        let title = {
            let lines = self.lines.borrow();
            let line = lines.iter().find(|line| line.id == Id::Field(field));
            line.map(|line| line.row.label()).unwrap_or_default()
        };
        let face = self.face.borrow();
        let asked = Asked {
            title: &title,
            items: face.items(),
            now: face.desk.typed_in(field),
            typed,
        };
        let weak = Rc::downgrade(self);
        let picker = Picker::new(&self.window, asked, move |id| {
            if let Some(view) = weak.upgrade() {
                view.touch(|face| face.picked(id));
            }
        });
        drop(face);
        self.shown(&picker.window);
        picker.begin();
        picker
    }

    fn sticks(self: &Rc<View>, names: &[&str]) -> Option<gtk::Window> {
        let weak = Rc::downgrade(self);
        choose(
            &self.window,
            &format!("{}\n{}", t("Which USB stick?", &[]), t(KEEPS, &[])),
            names,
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
