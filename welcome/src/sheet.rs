use std::rc::Rc;

use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::put;

use crate::stage::Scene;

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

    fn look_again(&self) {}
}

pub struct Sheet {
    pub root: gtk::Box,
    title: gtk::Label,
    lead: gtk::Label,
}

pub fn caption(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(None);
    label.add_css_class(class);
    label.set_xalign(0.0);
    label.set_wrap(true);
    put(&label, text);
    label
}

impl Sheet {
    pub fn new(title: &str, lead: &str) -> Rc<Sheet> {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("page");
        let (title, lead) = (caption(title, "title"), caption(lead, "lead"));
        root.append(&title);
        root.append(&lead);
        Rc::new(Sheet { root, title, lead })
    }

    pub fn told(&self) -> String {
        format!("{}. {}", self.title.text(), self.lead.text()).replace('\n', " ")
    }
}
