use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

use crate::column::{column, grown, whole};
use crate::logo::Logo;
use crate::sheet::Sheet;

const LEAST: i32 = 352;
const MOST: i32 = 460;
const SHARE: i32 = 30;
const GAP: i32 = 16;
const APART: i32 = 24;
const SMALL: i32 = 64;
const LARGE: i32 = 256;
const PERCENT: i32 = 4;

pub struct Pane {
    pub root: gtk::Box,
    words: gtk::Box,
    head: gtk::Box,
    logo: Logo,
    place: gtk::Label,
    title: gtk::Label,
    lead: gtk::Box,
    whole: gtk::Box,
    bar: gtk::ProgressBar,
    done: gtk::Label,
}

pub fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
}

pub fn beside(width: i32) -> bool {
    width >= grown(LEAST) + whole()
}

fn wide(width: i32) -> i32 {
    (width * SHARE / 100).clamp(grown(LEAST), grown(MOST))
}

impl Default for Pane {
    fn default() -> Pane {
        Pane::new()
    }
}

impl Pane {
    pub fn new() -> Pane {
        let title = gtk::Label::builder()
            .accessible_role(gtk::AccessibleRole::Heading)
            .xalign(0.0)
            .wrap(true)
            .build();
        title.add_css_class("title");
        let place = label("", "place");
        place.set_wrap(false);
        let bar = gtk::ProgressBar::builder()
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        bar.update_property(&[Property::Label(&t("The whole install", &[]))]);
        let done = label("", "about");
        done.add_css_class("figures");
        done.set_wrap(false);
        done.set_width_chars(PERCENT);
        done.set_xalign(1.0);
        let pane = Pane {
            root: gtk::Box::new(gtk::Orientation::Vertical, 0),
            words: gtk::Box::new(gtk::Orientation::Vertical, 0),
            head: gtk::Box::new(gtk::Orientation::Vertical, 0),
            logo: Logo::new(SMALL),
            place,
            title,
            lead: gtk::Box::new(gtk::Orientation::Vertical, GAP),
            whole: gtk::Box::new(gtk::Orientation::Horizontal, GAP),
            bar,
            done,
        };
        pane.root.add_css_class("pane");
        pane.root.set_hexpand(false);
        pane.words.add_css_class("words");
        pane.lead.add_css_class("lead");
        pane.whole.add_css_class("whole");
        pane.whole.append(&pane.bar);
        pane.whole.append(&pane.done);
        for each in [&pane.place, &pane.title] {
            each.set_valign(gtk::Align::BaselineFill);
            pane.head.append(each);
        }
        pane.words.append(&pane.head);
        pane.words.append(&pane.lead);
        pane.words.append(&pane.whole);
        let between = gtk::Box::builder().vexpand(true).build();
        pane.root.append(&column(&pane.words));
        pane.root.append(&between);
        pane.root.append(&pane.logo.area);
        pane
    }

    pub fn stand(&self, width: i32) {
        let beside = beside(width);
        self.root
            .set_width_request(if beside { wide(width) } else { -1 });
        let (way, apart) = match beside {
            true => (gtk::Orientation::Vertical, 0),
            false => (gtk::Orientation::Horizontal, APART),
        };
        self.head.set_orientation(way);
        self.place.set_margin_end(apart);
        self.logo.area.set_visible(beside);
        if let Some(between) = self.logo.area.prev_sibling() {
            between.set_visible(beside);
        }
    }

    pub fn brief(&self, wanted: bool) {
        self.lead.set_visible(!wanted);
    }

    pub fn show(&self, sheet: &Sheet, large: bool) {
        self.place.set_text(&sheet.place);
        self.place.set_visible(!sheet.place.is_empty());
        self.title.set_text(&sheet.title);
        let shown = std::iter::successors(self.lead.first_child(), |each| each.next_sibling());
        let shown: Vec<gtk::Label> = shown.filter_map(|each| each.downcast().ok()).collect();
        let texts = shown.iter().map(|each| each.text().to_string());
        if !texts.eq(sheet.lead.iter().cloned()) {
            shown.iter().for_each(|each| self.lead.remove(each));
            for text in &sheet.lead {
                let words = label(text, "about");
                words.set_max_width_chars(1);
                self.lead.append(&words);
            }
        }
        match sheet.grave {
            true => self.lead.add_css_class("grave"),
            false => self.lead.remove_css_class("grave"),
        }
        self.logo.size(if large { LARGE } else { SMALL });
        self.logo.moves(sheet.done.is_some());
        self.whole.set_visible(sheet.done.is_some());
        if let Some(done) = sheet.done {
            self.bar.set_fraction(done);
            self.done.set_text(&format!("{:.0}%", done * 100.0));
        }
    }
}
