use std::rc::Rc;

use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::{Mark, put};
use solanum_common::run;
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::stage::Scene;
use crate::tools::Command;

pub type Hint = (&'static str, String);

pub trait Page {
    fn sheet(&self) -> &Sheet;

    fn scene(&self) -> Scene;

    fn wanted(&self) -> bool {
        true
    }

    fn settled(&self) -> bool {
        true
    }

    fn first(&self) -> Option<gtk::Widget> {
        None
    }

    fn stops(&self) -> Vec<gtk::Widget> {
        self.first().into_iter().collect()
    }

    fn hints(&self, _focus: &gtk::Widget) -> Vec<Hint> {
        Vec::new()
    }

    fn list(&self) -> Option<String> {
        None
    }

    fn look_again(&self) {}
}

pub struct Sheet {
    pub root: gtk::Box,
    title: gtk::Label,
    lead: gtk::Label,
    said: gtk::Box,
    tick: gtk::Box,
    mark: Mark,
    words: gtk::Label,
}

pub fn tick() -> gtk::Box {
    let tick = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    tick.add_css_class("tick");
    tick.set_valign(gtk::Align::Center);
    tick
}

pub fn caption(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(None);
    label.add_css_class(class);
    label.set_xalign(0.0);
    label.set_wrap(true);
    put(&label, text);
    label
}

fn started(command: Command) -> Result<(), String> {
    let [program, args @ ..] = command else {
        return Ok(());
    };
    run::detach(program, args).map_err(|error| t("%s didn't start: %s", &[program, &error]))
}

impl Sheet {
    pub fn new(title: &str, lead: &str) -> Rc<Sheet> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("page");
        let (title, lead) = (caption(title, "title"), caption(lead, "lead"));
        let (tick, words) = (tick(), caption("", "words"));
        let mark = Mark::new(Status::Fail);
        mark.widget().set_valign(gtk::Align::Start);
        let said = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        said.add_css_class("said");
        said.add_css_class("done");
        said.set_visible(false);
        words.set_hexpand(true);
        said.append(&tick);
        said.append(mark.widget());
        said.append(&words);
        root.append(&title);
        root.append(&lead);
        root.append(&said);
        Rc::new(Sheet {
            root,
            title,
            lead,
            said,
            tick,
            mark,
            words,
        })
    }

    pub fn add(&self, widget: &impl IsA<gtk::Widget>) {
        self.root.append(widget);
    }

    pub fn title(&self, text: &str) {
        put(&self.title, text);
    }

    pub fn lead(&self, text: &str) {
        put(&self.lead, text);
    }

    fn say(&self, words: &str, failed: bool) {
        self.tick.set_visible(!failed);
        self.mark.widget().set_visible(failed);
        self.words.set_text(words);
        self.said.set_visible(true);
        self.root
            .announce(words, gtk::AccessibleAnnouncementPriority::Medium);
    }

    pub fn done(&self, words: &str) {
        self.say(words, false);
    }

    pub fn fail(&self, words: &str) {
        self.say(words, true);
    }

    pub fn hush(&self) {
        self.said.set_visible(false);
    }

    pub fn told(&self) -> String {
        format!("{}. {}", self.title.text(), self.lead.text()).replace('\n', " ")
    }

    pub fn offer(self: &Rc<Self>, label: &str, command: Command) -> gtk::Button {
        let button = gtk::Button::with_label(label);
        button.set_halign(gtk::Align::Start);
        let sheet = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            let Some(sheet) = sheet.upgrade() else {
                return;
            };
            match started(command) {
                Ok(()) => sheet.hush(),
                Err(why) => sheet.fail(&why),
            }
        });
        button
    }
}
