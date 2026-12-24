use std::cell::Cell;
use std::rc::Rc;

use os_core::places::Places;
use os_core::unconfirmed;
use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::sheet::{Page, Sheet};
use crate::stage::Scene;
use crate::tools;

const DISK: &str = "disk.json";
const TITLE: &str = "Your recovery key";
const CHECK: &str = "It opens your disk when you forget the password.\nNobody has typed it back yet, so check that the one you kept works, or make a new one.";
const BY_HAND: &str = "It opens your disk when you forget the password.\nNobody has typed it back yet: `solanum-disk key check` checks the one you kept, and `solanum-disk key make` makes a new one.";
const KEPT: &str =
    "It opens your disk when you forget the password.\nKeep it away from this computer.";

pub struct Recovery {
    sheet: Rc<Sheet>,
    check: Option<gtk::Button>,
    left: Cell<bool>,
}

impl Recovery {
    pub fn new() -> Rc<Recovery> {
        let places = Places::default();
        let noted = places.seen().join(DISK).is_file();
        let command = tools::first(tools::RECOVERY).filter(|_| noted);
        let lead = command.map_or(BY_HAND, |_| CHECK);
        let sheet = Sheet::new(&t(TITLE, &[]), &t(lead, &[]));
        let check = command.map(|command| {
            let check = sheet.offer(&t("Check it", &[]), command);
            check.add_css_class("main");
            sheet.add(&check);
            check
        });
        Rc::new(Recovery {
            sheet,
            check,
            left: Cell::new(unconfirmed::left(&places)),
        })
    }
}

impl Page for Recovery {
    fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    fn scene(&self) -> Scene {
        Scene::Key
    }

    fn wanted(&self) -> bool {
        self.left.get()
    }

    fn settled(&self) -> bool {
        !self.left.get()
    }

    fn first(&self) -> Option<gtk::Widget> {
        let check = self.check.clone().filter(|check| check.get_visible());
        check.map(gtk::Button::upcast)
    }

    fn look_again(&self) {
        if !self.left.get() || unconfirmed::left(&Places::default()) {
            return;
        }
        self.left.set(false);
        self.sheet.lead(&t(KEPT, &[]));
        self.sheet.done(&t("Nothing left to do here", &[]));
        self.check.iter().for_each(|check| check.set_visible(false));
    }
}
