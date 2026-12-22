use solanum_common::look::gtk;
use solanum_common::look::gtk::accessible::Property;
use solanum_common::look::gtk::prelude::*;
use solanum_common::words::t;

pub struct Log {
    pub root: gtk::ScrolledWindow,
    pub text: gtk::TextView,
    shown: Vec<String>,
}

impl Default for Log {
    fn default() -> Log {
        Log::new()
    }
}

impl Log {
    pub fn new() -> Log {
        let text = gtk::TextView::builder()
            .editable(false)
            .cursor_visible(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .build();
        text.update_property(&[Property::Label(&t("The log", &[]))]);
        text.set_monospace(true);
        let root = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .overlay_scrolling(false)
            .vexpand(true)
            .child(&text)
            .build();
        Log {
            root,
            text,
            shown: Vec::new(),
        }
    }

    fn follows(&self) -> bool {
        let place = self.root.vadjustment();
        place.value() + place.page_size() >= place.upper() - 1.0
    }

    fn down(&self) {
        let text = self.text.downgrade();
        gtk::glib::idle_add_local_once(move || {
            if let Some(text) = text.upgrade() {
                text.scroll_to_iter(&mut text.buffer().end_iter(), 0.0, false, 0.0, 1.0);
            }
        });
    }

    pub fn show(&mut self, log: &[String]) {
        if self.shown == log {
            return;
        }
        let (first, follows) = (self.shown.is_empty(), self.follows());
        let buffer = self.text.buffer();
        match log.strip_prefix(self.shown.as_slice()) {
            Some(more) if !first => {
                buffer.insert(&mut buffer.end_iter(), &format!("\n{}", more.join("\n")));
            }
            _ => buffer.set_text(&log.join("\n")),
        }
        self.shown = log.to_vec();
        if first {
            buffer.place_cursor(&buffer.end_iter());
        }
        if first || follows {
            self.down();
        }
    }
}
