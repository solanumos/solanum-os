use std::env;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use solanum_common::fs;
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::answers::Wishes;
use crate::desk::{AGAIN, Desk, Layout, Page};

const PLACE: &str = "RUNTIME_DIRECTORY";
const NAME: &str = "answers.json";
const MOST: u64 = 1 << 16;
const PRIVATE: u32 = 0o600;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Kept {
    pub page: Page,
    pub same: bool,
    pub reviewing: bool,
    pub emptied: bool,
    pub wishes: Wishes,
}

pub fn place() -> Option<PathBuf> {
    let folder = env::var_os(PLACE).filter(|folder| !folder.is_empty())?;
    Some(PathBuf::from(folder).join(NAME))
}

impl Kept {
    pub fn of(desk: &Desk) -> Kept {
        Kept {
            page: desk.page,
            same: desk.same,
            reviewing: desk.reviewing,
            emptied: desk.emptied,
            wishes: desk.wishes().clone(),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let text = serde_json::to_string(self).map_err(io::Error::other)?;
        fs::install(path, text.as_bytes(), PRIVATE)
    }

    pub fn read(path: &Path) -> Option<Kept> {
        serde_json::from_str(&fs::read_text(path, MOST).ok()?).ok()
    }
}

impl Desk {
    pub fn take_up(&mut self, kept: Kept) {
        let key = kept.wishes.key;
        self.answers.wishes = kept.wishes;
        self.keymap = Layout::Loading;
        self.same = kept.same;
        self.reviewing = kept.reviewing;
        self.page = match kept.page {
            page if page.asks() => page,
            _ => Page::Review,
        };
        let words = match kept.page {
            Page::Installing => {
                "The installer's screen closed while it was installing, which may stop the install. What was on the disk may be gone. You can install on it again"
            }
            Page::Done if key => {
                "SolanumOS was installed before this screen closed, and its recovery key can't be shown again. To start it, restart from the first page and type your disk password. Then make a new recovery key in Settings, under Privacy and security. Installing again erases the system you just installed"
            }
            Page::Done => {
                "SolanumOS was installed before this screen closed. To start it, restart from the first page. Installing again erases the system you just installed"
            }
            Page::Stopped => {
                "The install had stopped before this screen closed. What was on the disk may be gone. You can install on it again"
            }
            _ if kept.emptied => AGAIN,
            _ => return,
        };
        self.note = Some((Status::Warn, t(words, &[])));
    }
}
