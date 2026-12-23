use std::rc::Rc;

use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::sheet::{Page, Sheet};
use crate::stage::Scene;

pub struct Hello(Rc<Sheet>);

impl Hello {
    pub fn new(colours: bool, keys: bool) -> Rc<Hello> {
        let lead = match (colours, keys) {
            (true, true) => {
                "Choose your colours, try a few keys, and the desktop is yours.\nIt takes a minute."
            }
            (true, false) => "Choose your colours, and the desktop is yours.",
            (false, true) => "Try a few keys, and the desktop is yours.",
            (false, false) => "The desktop is yours.",
        };
        let sheet = Sheet::new(&t("Welcome to\nSolanumOS", &[]), &t(lead, &[]));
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
