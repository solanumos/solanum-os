use std::cell::RefCell;
use std::rc::Rc;

use solanum_common::look::gtk;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::network::Net;
use crate::sheet::{Page, Sheet};
use crate::stage::Scene;
use crate::tools;

const TITLE: &str = "Connect to Wi-Fi";
const WITHOUT: &str = "No network yet";
const ANY: &str = "Connect to a network";
const BY_CABLE: &str = "This computer's Wi-Fi wasn't found.\nA network cable works at once, and so does a phone that shares its internet by USB.";
const APART: &str = "This computer isn't connected yet.\nUpdates and new apps wait for a network.";
const JOINED: &str = "Updates and new apps can come now.";
const GONE: &str = "This computer's Wi-Fi can't be found any more.";

pub struct Wifi {
    sheet: Rc<Sheet>,
    choose: gtk::Button,
    missing: Option<gtk::Button>,
    net: RefCell<Net>,
}

impl Wifi {
    pub fn new() -> Option<Rc<Wifi>> {
        let command = tools::first(tools::NETWORK)?;
        let sheet = Sheet::new(&t(TITLE, &[]), &t(APART, &[]));
        let main = |label: &str, command| {
            let button = sheet.offer(label, command);
            button.add_css_class("main");
            sheet.add(&button);
            button
        };
        let choose = main(&t("Choose a network", &[]), command);
        let missing = tools::first(tools::MISSING);
        let missing = missing.map(|command| main(&t("See what's missing", &[]), command));
        Some(Rc::new(Wifi {
            sheet,
            choose,
            missing,
            net: RefCell::new(Net::Unknown),
        }))
    }

    pub fn heard(&self, net: Net) {
        let was = self.net.replace(net.clone());
        if was == net {
            return;
        }
        let held = self.first().is_some_and(|button| button.has_focus());
        self.choose.set_visible(net == Net::Apart);
        self.missing.iter().for_each(|missing| {
            missing.set_visible(net == Net::Without);
        });
        self.first().filter(|_| held).iter().for_each(|button| {
            button.grab_focus();
        });
        self.sheet.hush();
        let title = match &net {
            Net::Without => Some(WITHOUT),
            Net::Joined(_) => (was == Net::Without).then_some(ANY),
            _ => Some(TITLE),
        };
        title.iter().for_each(|title| {
            self.sheet.title(&t(title, &[]));
        });
        let lead = match &net {
            Net::Without => BY_CABLE,
            Net::Apart => APART,
            Net::Joined(name) => {
                self.sheet.done(&match name.is_empty() {
                    true => t("Connected", &[]),
                    false => t("Connected to %s", &[name]),
                });
                JOINED
            }
            Net::Unknown => GONE,
        };
        self.sheet.lead(&t(lead, &[]));
    }

    fn apart(&self) -> bool {
        matches!(*self.net.borrow(), Net::Without | Net::Apart)
    }
}

impl Page for Wifi {
    fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    fn scene(&self) -> Scene {
        Scene::Waves
    }

    fn wanted(&self) -> bool {
        self.apart()
    }

    fn settled(&self) -> bool {
        !self.apart()
    }

    fn first(&self) -> Option<gtk::Widget> {
        let mut buttons = std::iter::once(&self.choose).chain(&self.missing);
        let first = buttons.find(|button| button.get_visible());
        first.map(|button| button.clone().upcast())
    }
}
