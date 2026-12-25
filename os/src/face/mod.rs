mod over;
mod paint;
mod press;
mod screen;
mod sheet;
mod text;
mod work;

use std::io;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use os_core::answers::Field;
use os_core::choices::Choice;
use os_core::confirm::Confirm;
use os_core::desk::{Desk, Lists, Page, Then, wishes_here};
use os_core::disks::Stick;
use os_core::guard;
use os_core::kept::{self, Kept};
use os_core::qr;
use os_core::rows::Act;
use os_core::sticks::Save;
use os_core::talk::Heard;
use solanum_common::status::Status;
use solanum_common::tui::usable;
use solanum_common::words::t;

use over::{Ask, Over, Picker, View, What};
use paint::Place;
use press::Id;
pub use screen::Drawn;
use screen::{Bell, Screen};
pub use work::{Outside, Told, Work};
use work::{Teller, Worker};

const FRAME: Duration = Duration::from_millis(40);

pub struct Face {
    pub desk: Desk,
    pub left: bool,
    outside: Box<dyn Outside>,
    place: Place,
    held: Option<Id>,
    size: (usize, usize),
    over: Option<Over>,
}

impl Face {
    pub fn new(desk: Desk, leaves: bool, outside: Box<dyn Outside>) -> Face {
        let mut face = Face {
            desk,
            left: false,
            outside,
            place: Place {
                leaves,
                ..Place::default()
            },
            held: None,
            size: (0, 0),
            over: None,
        };
        let layout = face.desk.wishes().keyboard.clone();
        face.go(Then::Keyboard(layout));
        face.go(Then::Look);
        face.arrive();
        face
    }

    fn act(&mut self, act: &Act) {
        let page = self.desk.page;
        let then = self.desk.act(act);
        if self.desk.page != page || self.desk.page == Page::Review {
            self.arrive();
        }
        self.go(then);
        match act {
            Act::Pick(_) => self.reach(&Act::Next),
            _ => self.settle(),
        }
    }

    fn set(&mut self, field: Field, value: &str) {
        let then = self.desk.set(field, value);
        self.go(then);
        self.settle();
    }

    fn say(&mut self, status: Status, words: &str) {
        self.desk.note = Some((status, t(words, &[])));
    }

    fn go(&mut self, then: Then) {
        match then {
            Then::Stay => {}
            Then::Look => {
                let look = self.desk.looks();
                self.outside.does(Work::Look(look));
            }
            Then::Keyboard(id) => {
                let load = self.desk.loads();
                self.outside.does(Work::Keyboard(load, id));
            }
            Then::Ask(question) => self.over = Some(Over::Ask(Ask::new(question))),
            Then::Install(request) => self.outside.does(Work::Install(request)),
            Then::Stop => self.outside.does(Work::Stop),
            Then::Confirm => {
                let asks = Confirm::of(&self.desk);
                self.outside.does(Work::Confirm(asks));
            }
            Then::Restart => self.restart(false),
            Then::Firmware => self.restart(true),
            Then::ShowLog => self.over = Some(Over::View(View::log())),
            Then::ShowCode => self.code(),
            Then::SaveKey => self.sticks("save-key"),
            Then::SaveLog => self.sticks("save-log"),
        }
    }

    fn restart(&mut self, firmware: bool) {
        self.say(Status::Running, "The computer restarts");
        self.outside.does(Work::Restart(firmware));
    }

    fn code(&mut self) {
        let Some(key) = self.desk.progress.key() else {
            return;
        };
        let lines = qr::lines(key, text::console()).unwrap_or_default();
        let width = lines.first().map_or(0, |line| text::wide(line));
        let (needs, has) = ((width, lines.len() + 1), self.size);
        if needs.0 > has.0 || needs.1 > has.1 || width == 0 {
            let small = "The QR code needs %d columns and %d lines, and this screen has %d and %d. Write the key down, or save it to a stick";
            let small = t(small, &[&needs.0, &needs.1, &has.0, &has.1]);
            self.desk.note = Some((Status::Warn, small));
            return;
        }
        self.over = Some(Over::View(View::code(lines)));
    }

    fn sticks(&mut self, verb: &'static str) {
        self.say(Status::Running, "Looking for USB sticks");
        let target = self.desk.wishes().disk.clone();
        self.outside.does(Work::Sticks(verb, target));
    }

    fn pick_stick(&mut self, verb: &'static str, found: Vec<Stick>) {
        if found.is_empty() {
            let words = "Put in a USB stick other than the installer's, then choose it again. It has to be formatted, as FAT or exFAT for example, and one that holds an ISO doesn't count. A stick with no serial number isn't offered, since it can't be told from another";
            return self.say(Status::Warn, words);
        }
        self.desk.note = None;
        let choice = |stick: &Stick| Choice {
            id: stick.path.clone(),
            label: stick.name.clone(),
        };
        let items = found.iter().map(choice).collect();
        let title = t("Which USB stick?", &[]);
        let picker = Picker::new(What::Stick(verb, found), &title, items, "");
        self.over = Some(Over::Picker(picker));
    }

    fn save(&mut self, verb: &'static str, path: &str, sticks: &[Stick]) {
        let Some(stick) = sticks.iter().find(|stick| stick.path == path) else {
            return;
        };
        let key = self.desk.progress.key().unwrap_or_default();
        let wishes = self.desk.wishes();
        let asks = Save {
            stick: stick.path.clone(),
            id: stick.id.clone(),
            target: wishes.disk.clone(),
            host: wishes.host.clone(),
            key: if verb == "save-key" { key } else { "" }.to_string(),
        };
        let words = t("Saving to %s", &[&stick.name]);
        self.desk.note = Some((Status::Running, words));
        self.outside.does(Work::Save(verb, asks));
    }

    pub fn told(&mut self, told: Told) {
        match told {
            Told::Looked(looked) => {
                let (look, found) = *looked;
                let then = self.desk.looked(&look, found);
                self.go(then);
            }
            Told::Mapped(load, keymap, loaded) => {
                self.desk.mapped(load, loaded.map_or(keymap, Err));
            }
            Told::Heard(Heard::Said(event)) => self.desk.progress.heard(&event),
            Told::Heard(Heard::Ended(code, errors)) => {
                self.over = None;
                self.desk.ended(code, &errors);
                self.arrive();
            }
            Told::Sticks(verb, Ok(found)) => self.pick_stick(verb, found),
            Told::Saved(saved) => {
                let (page, back) = (self.desk.page, &self.desk.back);
                let safe = saved.is_ok() && page == Page::Done && back.is_empty();
                self.desk.put_away(saved);
                if safe {
                    self.reach(&Act::Restart);
                }
            }
            Told::Confirmed(told) => {
                let then = self.desk.confirmed(told);
                self.go(then);
            }
            Told::Restarts(Ok(())) => {}
            Told::Sticks(_, Err(why)) | Told::Restarts(Err(why)) => {
                self.desk.note = Some((Status::Fail, why));
            }
        }
        self.settle();
    }

    pub fn draw(&mut self, size: (usize, usize)) -> Drawn {
        self.size = size;
        match &mut self.over {
            Some(over) => over.draw(&self.desk.progress.log, size),
            None => paint::page(&self.desk, &mut self.place, size),
        }
    }
}

struct Keeper {
    kept: Kept,
}

impl Keeper {
    fn keep(&mut self, face: &mut Face) {
        let now = Kept::of(&face.desk);
        if now == self.kept {
            return;
        }
        if let Some(Err(error)) = kept::place().map(|path| now.save(&path)) {
            let words = "Your answers aren't kept if this screen closes: %s";
            face.desk.note = Some((Status::Warn, t(words, &[&error])));
        }
        self.kept = now;
    }
}

fn run(screen: &mut Screen, face: &mut Face, heard: &Receiver<Told>) -> io::Result<()> {
    let mut drawn: Option<Instant> = None;
    let mut keeper = Keeper {
        kept: Kept::of(&face.desk),
    };
    while !face.left {
        let since = drawn.map(|at| at.elapsed());
        let early = since.and_then(|since| FRAME.checked_sub(since));
        if early.is_none() {
            screen.draw(face.draw(screen.size()))?;
            drawn = Some(Instant::now());
        }
        if !screen.wait(early) {
            break;
        }
        while let Ok(told) = heard.try_recv() {
            face.told(told);
        }
        while let Some(key) = screen.key()? {
            drawn = None;
            face.press(&key);
        }
        keeper.keep(face);
    }
    Ok(())
}

pub fn open() -> Result<(), String> {
    if !usable() {
        return Err(t("The installer needs a terminal to show in", &[]));
    }
    guard::no_core();
    let failed = |error: io::Error| t("The screen didn't work: %s", &[&error]);
    let bell = Bell::new().map_err(failed)?;
    let (to, heard) = mpsc::channel();
    let mut screen = Screen::start(bell.clone()).map_err(failed)?;
    let mut desk = Desk::new(wishes_here(), Lists::read());
    let place = kept::place();
    if let Some(kept) = place.as_deref().and_then(Kept::read) {
        desk.take_up(kept);
    }
    let worker = Worker::new(Teller { to, bell });
    let mut face = Face::new(desk, place.is_none(), Box::new(worker));
    run(&mut screen, &mut face, &heard).map_err(failed)
}
