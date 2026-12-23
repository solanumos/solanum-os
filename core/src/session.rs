use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::texts;

pub const AGAIN: u8 = 75;
pub const WINDOW: &str = "/usr/bin/solanum-os-gtk";
pub const TEXT: &str = "/usr/bin/solanum-os";
pub const SWAY: &str = "/usr/bin/sway";
pub const SWAY_CONFIG: &str = "/usr/share/solanum/installer/sway.conf";
const SOON: Duration = Duration::from_secs(10);
const WHILE: Duration = Duration::from_secs(60);
const ENDS: usize = 3;
const ASKS_TEXT: &str = "solanum.text";
const CMDLINE: &str = "/proc/cmdline";
const SCREENS: &str = "/dev/dri";
const SCREEN: &str = "card";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Window,
    Text,
}

#[derive(Clone, Debug, Default)]
pub struct Ends {
    at: Vec<Duration>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub cmdline: String,
    pub screen: bool,
    pub window: bool,
}

pub fn wants_text(cmdline: &str) -> bool {
    let asks = |word: &str| {
        let rest = word.trim_matches('"').strip_prefix(ASKS_TEXT);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
    };
    cmdline.split_whitespace().any(asks)
}

impl Place {
    pub fn read() -> Place {
        let entries = fs::read_dir(SCREENS).into_iter().flatten().flatten();
        let mut names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        Place {
            cmdline: fs::read_to_string(CMDLINE).unwrap_or_default(),
            screen: names.any(|name| name.starts_with(SCREEN)),
            window: [SWAY, SWAY_CONFIG, WINDOW]
                .iter()
                .all(|path| Path::new(path).is_file()),
        }
    }

    pub fn first(&self) -> Way {
        match self.screen && self.window && !wants_text(&self.cmdline) {
            true => Way::Window,
            false => Way::Text,
        }
    }
}

impl Way {
    pub fn next(self, ran: Duration, code: Option<i32>) -> Way {
        match self {
            Way::Window if code == Some(i32::from(AGAIN)) || ran >= SOON => Way::Window,
            _ => Way::Text,
        }
    }
}

impl Ends {
    pub fn next(&mut self, way: Way, at: Duration, ran: Duration, code: Option<i32>) -> Way {
        if code != Some(i32::from(AGAIN)) {
            self.at.retain(|end| at.saturating_sub(*end) < WHILE);
            self.at.push(at);
        }
        match self.at.len() >= ENDS {
            true => Way::Text,
            false => way.next(ran, code),
        }
    }
}

pub fn keyboard(id: &str) -> Vec<(String, String)> {
    let text = texts::keyboard(id);
    let keys = ["MODEL", "LAYOUT", "VARIANT", "OPTIONS"];
    let pair = |key: &str| {
        let value = texts::value(&text, &format!("XKB{key}"));
        (format!("XKB_DEFAULT_{key}"), value.to_string())
    };
    keys.into_iter().map(pair).collect()
}
