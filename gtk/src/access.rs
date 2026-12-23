use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;

use serde::{Deserialize, Serialize};
use solanum_common::look::gtk;
use solanum_common::words::t;
use solanum_common::{fs, log, run};

const NAME: &str = "window.json";
const MOST: u64 = 1 << 12;
const PRIVATE: u32 = 0o600;
const READER: &str = "orca";
const VOICE: &str = "spd-say";
const LARGER: (i32, i32) = (3, 2);
const DOTS: i32 = 96 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Wants {
    pub reader: bool,
    pub large: bool,
}

pub struct Access {
    pub wants: Cell<Wants>,
    place: Option<PathBuf>,
    reader: RefCell<Option<Child>>,
    usual: i32,
}

impl Wants {
    pub fn read(path: &Path) -> Option<Wants> {
        serde_json::from_str(&fs::read_text(path, MOST).ok()?).ok()
    }

    pub fn save(self, path: &Path) -> io::Result<()> {
        let text = serde_json::to_string(&self).map_err(io::Error::other)?;
        fs::install(path, text.as_bytes(), PRIVATE)
    }
}

fn start() -> io::Result<Child> {
    Command::new(READER)
        .arg("--replace")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn end(mut child: Child) {
    let id = i32::try_from(child.id()).unwrap_or_default();
    if id > 0 && matches!(child.try_wait(), Ok(None)) {
        unsafe { libc::kill(id, libc::SIGTERM) };
    }
    let _ = child.wait();
}

fn say(words: String) {
    if let Err(error) = run::detach(VOICE, &[words]) {
        log::warn(format_args!("nothing is said aloud: {error}"));
    }
}

fn dots() -> i32 {
    let found = gtk::Settings::default().map_or(DOTS, |settings| settings.gtk_xft_dpi());
    if found > 0 { found } else { DOTS }
}

impl Access {
    pub fn new(beside: Option<&Path>) -> Access {
        let place = beside.map(|path| path.with_file_name(NAME));
        let kept = place.as_deref().and_then(Wants::read);
        let access = Access {
            wants: Cell::new(Wants::default()),
            usual: dots(),
            reader: RefCell::default(),
            place,
        };
        match kept {
            Some(kept) => {
                if kept.large {
                    access.enlarge();
                }
                let read = if kept.reader {
                    access.read_aloud()
                } else {
                    Ok(())
                };
                if let Err(why) = read {
                    log::warn(why);
                }
            }
            None => access.greet(),
        }
        access.keep();
        access
    }

    fn greet(&self) {
        if self.place.is_some() {
            say(t(
                "SolanumOS installer. Press F2 for the screen reader, or F3 for larger text.",
                &[],
            ));
        }
    }

    fn keep(&self) {
        let saved = self.place.as_ref().map(|path| self.wants.get().save(path));
        if let Some(Err(error)) = saved {
            log::warn(format_args!(
                "the screen reader and the text size aren't kept: {error}"
            ));
        }
    }

    pub fn enlarge(&self) {
        let wants = self.wants.get();
        let large = !wants.large;
        self.wants.set(Wants { large, ..wants });
        self.keep();
    }

    pub fn fit(&self) {
        let large = self.wants.get().large;
        let (times, by) = if large { LARGER } else { (1, 1) };
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_xft_dpi(self.usual / by * times);
        }
    }

    pub fn read_aloud(&self) -> Result<(), String> {
        let wants = self.wants.get();
        let running = self.reader.take().and_then(|mut child| {
            let there = matches!(child.try_wait(), Ok(None));
            there.then_some(child)
        });
        let reader = running.is_none();
        match running {
            Some(child) => {
                thread::spawn(move || end(child));
            }
            None => {
                let words = "The screen reader, Orca, can't start: %s";
                let child = start().map_err(|error| t(words, &[&error]))?;
                self.reader.replace(Some(child));
            }
        }
        self.wants.set(Wants { reader, ..wants });
        self.keep();
        Ok(())
    }

    pub fn end(&self) {
        if let Some(child) = self.reader.take() {
            end(child);
        }
    }
}
