use std::rc::Rc;

use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::sheet::{Page, Sheet};
use crate::stage::Scene;

pub struct Hello(Rc<Sheet>);

impl Hello {
    pub fn new() -> Rc<Hello> {
        let sheet = Sheet::new(
            &t("Welcome to\nSolanumOS", &[]),
            &t("The desktop is yours.", &[]),
        );
        sheet.root.add_css_class("hello");
        sheet.root.set_valign(gtk::Align::Center);
        Rc::new(Hello(sheet))
    }
}

impl Page for Hello {
    fn sheet(&self) -> &Sheet {
        &self.0
    }

    fn scene(&self) -> Scene {
        Scene::Hello
    }
}
