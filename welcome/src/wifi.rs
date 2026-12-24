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
const APART: &str = "This computer isn't connected yet.\nUpdates and new apps wait for a network.";
const JOINED: &str = "Updates and new apps can come now.";
const GONE: &str = "This computer's Wi-Fi can't be found any more.";

pub struct Wifi {
    sheet: Rc<Sheet>,
    choose: gtk::Button,
    net: RefCell<Net>,
}

impl Wifi {
    pub fn new() -> Option<Rc<Wifi>> {
        let command = tools::first(tools::NETWORK)?;
        let sheet = Sheet::new(&t(TITLE, &[]), &t(APART, &[]));
        let choose = sheet.offer(&t("Choose a network", &[]), command);
        choose.add_css_class("main");
        sheet.add(&choose);
        Some(Rc::new(Wifi {
            sheet,
            choose,
            net: RefCell::new(Net::Unknown),
        }))
    }

    pub fn heard(&self, net: Net) {
        if *self.net.borrow() == net {
            return;
        }
        self.choose.set_visible(net == Net::Apart);
        self.sheet.hush();
        let lead = match &net {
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
        self.net.replace(net);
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
        *self.net.borrow() == Net::Apart
    }

    fn settled(&self) -> bool {
        *self.net.borrow() != Net::Apart
    }

    fn first(&self) -> Option<gtk::Widget> {
        let choose = Some(self.choose.clone()).filter(|choose| choose.get_visible());
        choose.map(gtk::Button::upcast)
    }
}
