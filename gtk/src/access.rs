use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use solanum_common::look::gtk;
use solanum_common::words::t;
use solanum_common::{fs, log, run};

const NAME: &str = "window.json";
const MOST: u64 = 1 << 12;
const PRIVATE: u32 = 0o600;
const READER: &str = "orca";
const VOICE: &str = "spd-say";
const HABITS: &str = "orca-customizations.py";
const HERE: &str = "/usr/share/solanum/installer";
const OWN: &str = "orca";
const LARGER: (i32, i32) = (3, 2);
const ROOMY: (i32, i32) = (5, 4);
const DOTS: i32 = 96 * 1024;
const PATIENCE: Duration = Duration::from_millis(1500);
const NAP: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Wants {
    pub reader: bool,
    pub large: bool,
    pub keys: bool,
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

fn habits(place: &Path) -> io::Result<PathBuf> {
    let folder = place.with_file_name(OWN);
    std::fs::create_dir_all(&folder)?;
    std::fs::copy(Path::new(HERE).join(HABITS), folder.join(HABITS))?;
    Ok(folder)
}

fn start(place: Option<&Path>) -> io::Result<Child> {
    let mut reader = Command::new(READER);
    reader.arg("--replace");
    match place.map(habits) {
        Some(Ok(folder)) => {
            reader.arg("--user-prefs").arg(folder);
        }
        Some(Err(error)) => {
            log::warn(format_args!("Orca starts with its usual settings: {error}"));
        }
        None => {}
    }
    reader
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
    let until = Instant::now() + PATIENCE;
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
        thread::sleep(NAP);
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub fn say(words: String) {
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
                if kept.keys {
                    access.draw_keys();
                }
                if kept.large {
                    access.enlarge();
                }
                let read = if kept.reader {
                    access.read_aloud("")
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

    pub fn fit(&self, roomy: bool) {
        let large = self.wants.get().large;
        let mut dots = self.usual;
        for (wanted, (times, by)) in [(large, LARGER), (roomy, ROOMY)] {
            if wanted {
                dots = dots / by * times;
            }
        }
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_xft_dpi(dots);
        }
    }

    pub fn draw_keys(&self) -> bool {
        let wants = self.wants.get();
        let keys = !wants.keys;
        self.wants.set(Wants { keys, ..wants });
        self.keep();
        keys
    }

    pub fn read_aloud(&self, page: &str) -> Result<(), String> {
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
                let child = start(self.place.as_deref());
                let child = child.map_err(|error| t(words, &[&error]))?;
                self.reader.replace(Some(child));
                if !page.is_empty() {
                    say(t("The screen reader starts. %s", &[&page]));
                }
            }
        }
        self.wants.set(Wants { reader, ..wants });
        self.keep();
        Ok(())
    }

    pub fn fell_silent(&self) -> bool {
        let mut reader = self.reader.borrow_mut();
        let ended = |child: &mut Child| !matches!(child.try_wait(), Ok(None));
        if !reader.as_mut().is_some_and(ended) {
            return false;
        }
        reader.take();
        let wants = self.wants.get();
        self.wants.set(Wants {
            reader: false,
            ..wants
        });
        self.keep();
        true
    }

    pub fn end(&self) {
        if let Some(child) = self.reader.take() {
            end(child);
        }
    }
}
