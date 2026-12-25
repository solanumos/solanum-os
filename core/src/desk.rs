use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use solanum_common::status::Status;
use solanum_common::words::t;

use crate::answers::{self, Answers, Fault, Field, Wishes};
use crate::choices::{self, Choice, ENGLISH, UTC};
use crate::drivers::Driver;
use crate::keymap::{self, Keymap};
use crate::progress::{End, Progress};
use crate::report::{Report, Said, Shown};
use crate::request;
use crate::rows::Act;
use crate::texts;

const HOST: &str = "solanum";
pub(crate) const AGAIN: &str = "The keyboard changed, so type your passwords again";
const KEYBOARD: &str = "/etc/default/keyboard";
const ZONE: &str = "/etc/timezone";
const LAST: usize = 8;
pub const YES: &str = "yes";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Page {
    #[default]
    Welcome,
    Disk,
    Lock,
    You,
    Time,
    Review,
    Installing,
    Done,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Leave,
    NoKey,
    Stop,
    Unkept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    Stay,
    Look,
    Keyboard(String),
    Ask(Question),
    Install(String),
    Stop,
    Confirm,
    Restart,
    Firmware,
    ShowLog,
    ShowCode,
    SaveKey,
    SaveLog,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Told {
    #[default]
    No,
    Now,
    Yes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    pub field: Option<Field>,
    pub words: String,
}

#[derive(Clone)]
pub(crate) enum Layout {
    Loading,
    Ready(Keymap),
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub layouts: Vec<Choice>,
    pub languages: Vec<Choice>,
    pub zones: Vec<Choice>,
}

#[derive(Clone, Debug)]
pub struct Look {
    pub number: usize,
    pub wishes: Wishes,
}

#[derive(Clone)]
pub struct Desk {
    pub page: Page,
    pub reviewing: bool,
    pub answers: Answers,
    pub same: bool,
    pub typed: String,
    pub back: String,
    pub looking: bool,
    pub emptied: bool,
    looks: usize,
    loads: usize,
    pub unread: String,
    pub report: Option<Report>,
    pub note: Option<(Status, String)>,
    pub lists: Lists,
    pub progress: Progress,
    on_stick: bool,
    pub(crate) twice: String,
    pub(crate) again: String,
    suggested: String,
    asked: (String, String),
    told: Told,
    restarts: bool,
    pub(crate) keymap: Layout,
}

impl Page {
    pub const ASKED: [Page; 6] = [
        Page::Welcome,
        Page::Disk,
        Page::Lock,
        Page::You,
        Page::Time,
        Page::Review,
    ];

    pub fn title(self) -> String {
        let title = match self {
            Page::Welcome => "Welcome",
            Page::Disk => "Disk",
            Page::Lock => "Disk password",
            Page::You => "You",
            Page::Time => "Time zone",
            Page::Review => "Review",
            Page::Installing => "Installing",
            Page::Done => "Installed",
            Page::Stopped => "Stopped",
        };
        t(title, &[])
    }

    pub fn place(self) -> Option<(usize, usize)> {
        let at = Page::ASKED.iter().position(|page| *page == self)?;
        Some((at + 1, Page::ASKED.len()))
    }

    pub fn asks(self) -> bool {
        self.place().is_some()
    }
}

impl Lists {
    pub fn read() -> Lists {
        Lists {
            layouts: choices::layouts(),
            languages: choices::languages(),
            zones: choices::zones(),
        }
    }
}

impl From<Fault> for Wrong {
    fn from(fault: Fault) -> Wrong {
        Wrong {
            field: Some(fault.field),
            words: fault.words,
        }
    }
}

fn wrong(field: Field, words: &str) -> Option<Wrong> {
    Some(Wrong {
        field: Some(field),
        words: t(words, &[]),
    })
}

fn said(said: &Said) -> Wrong {
    Wrong {
        field: None,
        words: said.words.clone(),
    }
}

fn first_name(name: &str) -> String {
    let first = name.trim().to_lowercase();
    let first = first.split_whitespace().next().unwrap_or_default();
    let fits = |letter: &char| letter.is_ascii_lowercase() || letter.is_ascii_digit();
    let kept: String = first.chars().filter(fits).collect();
    kept.trim_start_matches(|letter: char| letter.is_ascii_digit())
        .to_string()
}

pub fn wishes_here() -> Wishes {
    let text = |path: &str| fs::read_to_string(Path::new(path)).unwrap_or_default();
    let keyboard = text(KEYBOARD);
    let layout = texts::layouts(&keyboard).first().copied().unwrap_or("us");
    let zone = text(ZONE);
    let zone = match zone.trim() {
        "Etc/UTC" | UTC => "",
        zone => zone,
    };
    Wishes {
        host: HOST.to_string(),
        zone: zone.to_string(),
        keyboard: layout.to_string(),
        locale: ENGLISH.to_string(),
        ..Wishes::default()
    }
}

impl Desk {
    pub fn new(wishes: Wishes, lists: Lists) -> Desk {
        Desk {
            page: Page::Welcome,
            reviewing: false,
            answers: Answers {
                wishes,
                ..Answers::default()
            },
            same: false,
            typed: String::new(),
            back: String::new(),
            looking: false,
            emptied: false,
            looks: 0,
            loads: 0,
            unread: String::new(),
            report: None,
            note: None,
            lists,
            progress: Progress::default(),
            on_stick: false,
            twice: String::new(),
            again: String::new(),
            suggested: String::new(),
            asked: Default::default(),
            told: Told::No,
            restarts: false,
            keymap: Layout::Loading,
        }
    }

    pub fn wishes(&self) -> &Wishes {
        &self.answers.wishes
    }

    pub fn choices(&self, field: Field) -> &[Choice] {
        match field {
            Field::Keyboard => &self.lists.layouts,
            Field::Locale => &self.lists.languages,
            Field::Zone => &self.lists.zones,
            _ => &[],
        }
    }

    pub fn disks(&self) -> &[Shown] {
        self.report.as_ref().map_or(&[], |report| &report.disks)
    }

    pub fn picked(&self) -> Option<&Shown> {
        let wishes = self.wishes();
        let mut disks = self.disks().iter();
        disks.find(|disk| disk.path == wishes.disk && disk.id == wishes.disk_id)
    }

    pub fn builds(&self) -> bool {
        let report = self.report.as_ref();
        report.is_some_and(|report| report.graphics.driver == Driver::Nvidia.word())
    }

    pub fn disk_name(&self) -> &str {
        self.picked().map_or("", |disk| disk.name.as_str())
    }

    pub fn looks(&mut self) -> Look {
        self.looks += 1;
        self.looking = true;
        let wishes = self.wishes();
        self.asked = (wishes.disk.clone(), wishes.disk_id.clone());
        Look {
            number: self.looks,
            wishes: self.wishes().clone(),
        }
    }

    pub fn looked(&mut self, look: &Look, found: Result<Report, String>) -> Then {
        if look.number != self.looks {
            return Then::Stay;
        }
        let asked = &look.wishes;
        let same = |wishes: &Wishes| {
            (&wishes.disk, &wishes.disk_id, wishes.free_driver)
                == (&asked.disk, &asked.disk_id, asked.free_driver)
        };
        if !same(self.wishes()) {
            return Then::Look;
        }
        self.looking = false;
        match found {
            Ok(report) => {
                self.unread.clear();
                self.report = Some(report);
            }
            Err(why) => {
                self.unread = why;
                self.report = None;
            }
        }
        Then::Stay
    }

    pub fn loads(&mut self) -> usize {
        self.loads += 1;
        self.loads
    }

    pub fn mapped(&mut self, load: usize, found: Result<Keymap, String>) {
        if load != self.loads {
            return;
        }
        let early = matches!(self.keymap, Layout::Loading) && found.is_ok();
        self.keymap = match found {
            Ok(keymap) => Layout::Ready(keymap),
            Err(why) => {
                let words = "%s. Pick your keyboard on the first page again to load it once more";
                let why = t(words, &[&why]);
                self.note = Some((Status::Warn, why.clone()));
                Layout::Failed(why)
            }
        };
        let typed = [
            &self.answers.password,
            &self.twice,
            &self.answers.secret,
            &self.again,
        ];
        if early && typed.iter().any(|text| !text.is_empty()) {
            self.forget();
            let words = "Your keyboard's layout is loaded now. Type the passwords again";
            self.note = Some((Status::Warn, t(words, &[])));
        }
    }

    fn forget(&mut self) {
        self.answers.password.clear();
        self.answers.secret.clear();
        self.twice.clear();
        self.again.clear();
    }

    fn secret(&self) -> &str {
        match self.same {
            true => &self.answers.password,
            false => &self.answers.secret,
        }
    }

    pub fn whole(&self) -> Answers {
        Answers {
            secret: self.secret().to_string(),
            ..self.answers.clone()
        }
    }

    fn wrong_welcome(&self) -> Option<Wrong> {
        let Some(report) = &self.report else {
            let words = match self.unread.is_empty() {
                true => t(
                    "The installer is still looking at this computer. Try again in a moment",
                    &[],
                ),
                false => self.unread.clone(),
            };
            return Some(Wrong { field: None, words });
        };
        let wishes = self.wishes();
        let faults = answers::keyboard_fault(&wishes.keyboard)
            .or_else(|| answers::locale_fault(&wishes.locale));
        let block = report.blocks.first().map(said);
        block.or_else(|| faults.map(Wrong::from))
    }

    fn wrong_disk(&self) -> Option<Wrong> {
        let wishes = self.wishes();
        if wishes.disk.is_empty() {
            return wrong(Field::Disk, "Pick a disk first");
        }
        let asked = (wishes.disk.clone(), wishes.disk_id.clone());
        let Some(report) = self.report.as_ref().filter(|_| self.asked == asked) else {
            return wrong(Field::Disk, "The installer is still looking at the disk");
        };
        if self.looking {
            return wrong(Field::Disk, "The installer is still looking at the disk");
        }
        report.refusals.first().map(said)
    }

    fn wrong_lock(&self) -> Option<Wrong> {
        let password = &self.answers.password;
        if let Some(fault) = answers::lock_fault(password, &self.twice) {
            return Some(fault.into());
        }
        let words = match &self.keymap {
            Layout::Loading => t(
                "Your keyboard's layout is still being loaded. Try again in a moment",
                &[],
            ),
            Layout::Failed(why) => why.clone(),
            Layout::Ready(keymap) => keymap::untypable(keymap.lacks(password)?),
        };
        Some(Wrong {
            field: Some(Field::Password),
            words,
        })
    }

    fn wrong_you(&self) -> Option<Wrong> {
        let again = match self.same {
            true => self.secret(),
            false => &self.again,
        };
        let fault = answers::you_fault(&self.whole(), again)?;
        let field = match fault.field {
            Field::Secret | Field::Again if self.same => Field::Same,
            field => field,
        };
        Some(Wrong {
            field: Some(field),
            words: fault.words,
        })
    }

    fn wrong_review(&self) -> Option<Wrong> {
        let asked = Page::ASKED.iter().filter(|page| **page != Page::Review);
        let before = asked.into_iter().find_map(|page| self.wrong(*page));
        before.or_else(|| self.wrong_name())
    }

    fn wrong_name(&self) -> Option<Wrong> {
        let name = self.disk_name();
        if !name.is_empty() && self.typed == name {
            return None;
        }
        let words = "Type %s first, so that the right disk is erased";
        Some(Wrong {
            field: Some(Field::Typed),
            words: t(words, &[&name]),
        })
    }

    pub fn wrong(&self, page: Page) -> Option<Wrong> {
        match page {
            Page::Welcome => self.wrong_welcome(),
            Page::Disk => self.wrong_disk(),
            Page::Lock => self.wrong_lock(),
            Page::You => self.wrong_you(),
            Page::Time => answers::time_fault(&self.wishes().zone).map(Wrong::from),
            Page::Review => self.wrong_review(),
            Page::Installing | Page::Done | Page::Stopped => None,
        }
    }

    pub fn begins_on(&self) -> Option<Field> {
        match self.page {
            Page::Review => Some(Field::Typed),
            Page::You if self.wishes().name.is_empty() && self.wishes().user.is_empty() => {
                Some(Field::Name)
            }
            page => self.wrong(page).and_then(|wrong| wrong.field),
        }
    }

    fn turn(&mut self, page: Page) -> Then {
        self.page = page;
        if page != Page::Review {
            return Then::Stay;
        }
        self.reviewing = false;
        self.typed.clear();
        Then::Look
    }

    fn unasked(&self) -> Option<Page> {
        let empty = [
            (Page::Lock, self.answers.password.is_empty()),
            (Page::You, self.secret().is_empty()),
        ];
        let mut empty = empty.into_iter().filter(|(_, empty)| *empty);
        empty
            .find(|(page, _)| *page != self.page)
            .map(|(page, _)| page)
    }

    pub fn returns(&self) -> bool {
        self.reviewing && self.unasked().is_none()
    }

    fn next(&mut self) -> Then {
        if let Some(wrong) = self.wrong(self.page) {
            self.note = Some((Status::Warn, wrong.words));
            return Then::Stay;
        }
        let at = self.page.place().map_or(0, |(at, _)| at);
        match (self.reviewing, Page::ASKED.get(at)) {
            (true, _) => self.turn(self.unasked().unwrap_or(Page::Review)),
            (false, Some(page)) => self.turn(*page),
            (false, None) => Then::Stay,
        }
    }

    pub fn go_back(&mut self) -> Then {
        self.note = None;
        let at = self.page.place().map_or(0, |(at, _)| at);
        match (self.page.asks(), self.reviewing) {
            (false, _) => Then::Stay,
            (true, true) => self.turn(Page::Review),
            (true, false) if at > 1 => self.turn(Page::ASKED[at - 2]),
            (true, false) => Then::Stay,
        }
    }

    fn open(&mut self, page: Page) -> Then {
        self.reviewing = true;
        self.turn(page)
    }

    pub fn stray(&mut self) -> Option<Then> {
        let asked = Page::ASKED.iter().filter(|page| **page != Page::Review);
        for page in asked {
            if let Some(wrong) = self.wrong(*page) {
                self.note = Some((Status::Warn, wrong.words));
                return Some(self.open(*page));
            }
        }
        None
    }

    fn unready(&mut self) -> Option<Then> {
        if self.looking {
            let words = "The installer is still looking at the disk";
            self.note = Some((Status::Running, t(words, &[])));
            return Some(Then::Stay);
        }
        if let Some(then) = self.stray() {
            return Some(then);
        }
        let wrong = self.wrong_name()?;
        self.note = Some((Status::Warn, wrong.words));
        Some(Then::Stay)
    }

    fn install(&mut self) -> Then {
        if let Some(then) = self.unready() {
            return then;
        }
        match self.wishes().key {
            true => self.begin(),
            false => Then::Ask(Question::NoKey),
        }
    }

    fn begin(&mut self) -> Then {
        let request = request::written(&self.whole(), &self.typed);
        self.typed.clear();
        self.back.clear();
        self.on_stick = false;
        self.told = Told::No;
        self.progress = Progress::begin();
        self.page = Page::Installing;
        Then::Install(request)
    }

    fn pick(&mut self, path: &str) -> Then {
        let disk = self.disks().iter().find(|disk| disk.path == path);
        let Some(disk) = disk.filter(|disk| disk.refusals.is_empty()) else {
            return Then::Stay;
        };
        let (path, id) = (disk.path.clone(), disk.id.clone());
        self.answers.wishes.disk = path;
        self.answers.wishes.disk_id = id;
        Then::Look
    }

    pub fn typed_back(&self) -> bool {
        let Some(key) = self.progress.key() else {
            return true;
        };
        let last = &key[key.len().saturating_sub(LAST)..];
        self.back.trim().eq_ignore_ascii_case(last)
    }

    pub fn key_is_safe(&self) -> bool {
        self.on_stick || self.typed_back()
    }

    fn confirm(&mut self) -> Then {
        let typed = self.progress.key().is_some() && self.typed_back();
        if !typed || self.told != Told::No {
            return Then::Stay;
        }
        self.told = Told::Now;
        Then::Confirm
    }

    pub fn confirmed(&mut self, told: Result<(), String>) -> Then {
        self.told = match told {
            Ok(()) => Told::Yes,
            Err(why) => {
                let words =
                    "They match, but the new system will ask you to check the key once more: %s";
                self.note = Some((Status::Warn, t(words, &[&why])));
                Told::No
            }
        };
        match std::mem::take(&mut self.restarts) {
            true => Then::Restart,
            false => Then::Stay,
        }
    }

    fn restart(&mut self) -> Then {
        match self.page == Page::Done && !self.key_is_safe() {
            true => Then::Ask(Question::Unkept),
            false => self.leave(),
        }
    }

    fn leave(&mut self) -> Then {
        if self.told != Told::Now {
            return Then::Restart;
        }
        self.restarts = true;
        let words = "The computer restarts as soon as the new system knows you have the key";
        self.note = Some((Status::Running, t(words, &[])));
        Then::Stay
    }

    pub fn act(&mut self, act: &Act) -> Then {
        self.note = None;
        match act {
            Act::Next => self.next(),
            Act::Look => Then::Look,
            Act::Pick(path) => self.pick(path),
            Act::Open(page) => self.open(*page),
            Act::Install => self.install(),
            Act::Firmware => Then::Firmware,
            Act::Leave => Then::Ask(Question::Leave),
            Act::Restart => self.restart(),
            Act::Stop => Then::Ask(Question::Stop),
            Act::ShowLog => Then::ShowLog,
            Act::ShowCode => Then::ShowCode,
            Act::SaveKey => Then::SaveKey,
            Act::SaveLog => Then::SaveLog,
            Act::Again => {
                self.reviewing = false;
                self.turn(Page::Review)
            }
        }
    }

    pub fn agreed(&mut self, question: Question) -> Then {
        match question {
            Question::Leave => Then::Restart,
            Question::NoKey => self.unready().unwrap_or_else(|| self.begin()),
            Question::Stop => {
                self.progress.stopping = true;
                Then::Stop
            }
            Question::Unkept => self.leave(),
        }
    }

    pub fn declined(&mut self, question: Question) {
        if question == Question::NoKey {
            self.answers.wishes.key = true;
            let words = "The recovery key is on again. Choose Install once more";
            self.note = Some((Status::Pass, t(words, &[])));
        }
    }

    pub fn set(&mut self, field: Field, value: &str) -> Then {
        self.note = None;
        let on = value == YES;
        let wishes = &mut self.answers.wishes;
        match field {
            Field::Keyboard => return self.set_keyboard(value),
            Field::Locale => wishes.locale = value.to_string(),
            Field::Zone => wishes.zone = value.to_string(),
            Field::User => wishes.user = value.to_lowercase(),
            Field::Host => wishes.host = value.to_lowercase(),
            Field::Name => {
                wishes.name = value.to_string();
                if wishes.user.is_empty() || wishes.user == self.suggested {
                    self.suggested = first_name(value);
                    wishes.user.clone_from(&self.suggested);
                }
            }
            Field::Key => wishes.key = on,
            Field::Free => {
                wishes.free_driver = on;
                return Then::Look;
            }
            Field::Same => self.same = on,
            Field::Password => {
                self.emptied = false;
                self.answers.password = value.to_string();
            }
            Field::Twice => self.twice = value.to_string(),
            Field::Secret => self.answers.secret = value.to_string(),
            Field::Again => self.again = value.to_string(),
            Field::Typed => self.typed = value.to_string(),
            Field::Back => {
                self.back = value.to_string();
                return self.confirm();
            }
            Field::Disk => {}
        }
        Then::Stay
    }

    fn set_keyboard(&mut self, id: &str) -> Then {
        let failed = matches!(self.keymap, Layout::Failed(_));
        if self.wishes().keyboard == id && !failed {
            return Then::Stay;
        }
        self.answers.wishes.keyboard = id.to_string();
        if !(self.answers.password.is_empty() && self.answers.secret.is_empty()) {
            self.emptied = true;
            self.note = Some((Status::Warn, t(AGAIN, &[])));
        }
        self.forget();
        self.keymap = Layout::Loading;
        Then::Keyboard(id.to_string())
    }

    pub fn typed_in(&self, field: Field) -> &str {
        let wishes = self.wishes();
        match field {
            Field::User => &wishes.user,
            Field::Name => &wishes.name,
            Field::Host => &wishes.host,
            Field::Password => &self.answers.password,
            Field::Twice => &self.twice,
            Field::Secret => &self.answers.secret,
            Field::Again => &self.again,
            Field::Typed => &self.typed,
            Field::Back => &self.back,
            Field::Keyboard => &wishes.keyboard,
            Field::Locale => &wishes.locale,
            Field::Zone => &wishes.zone,
            Field::Disk => &wishes.disk,
            Field::Key | Field::Free | Field::Same => "",
        }
    }

    pub fn is_on(&self, field: Field) -> bool {
        match field {
            Field::Key => self.wishes().key,
            Field::Free => self.wishes().free_driver,
            Field::Same => self.same,
            _ => false,
        }
    }

    pub fn ended(&mut self, code: Option<i32>, errors: &str) {
        self.progress.ended(code, errors);
        self.note = None;
        self.page = match self.progress.end {
            Some(End::Done) => Page::Done,
            _ => Page::Stopped,
        };
    }

    pub fn put_away(&mut self, saved: Result<String, String>) {
        self.note = Some(match saved {
            Ok(words) => {
                self.on_stick = self.page == Page::Done;
                (Status::Pass, words)
            }
            Err(why) => (Status::Fail, why),
        });
    }
}

impl Question {
    pub fn title(self) -> String {
        let title = match self {
            Question::Leave => "Leave the installer?",
            Question::NoKey => "Install without a recovery key?",
            Question::Stop => "Stop the install?",
            Question::Unkept => "Restart before the key is safe?",
        };
        t(title, &[])
    }

    pub fn words(self) -> String {
        let words = match self {
            Question::Leave => {
                "The computer restarts as it is now. Take the stick out once the screen goes dark."
            }
            Question::NoKey => {
                "Without one, a forgotten disk password means nothing on the disk can be read again."
            }
            Question::Stop => {
                "What's running ends first, which can take some minutes. What's erased stays erased."
            }
            Question::Unkept => {
                "It's shown only now, and never again. Save it to a stick, or type its last eight letters back."
            }
        };
        t(words, &[])
    }

    pub fn answers(self) -> [String; 2] {
        let answers = match self {
            Question::Leave => ["Go back", "Restart"],
            Question::NoKey => ["Make a recovery key", "Install without one"],
            Question::Stop => ["Go on installing", "Stop"],
            Question::Unkept => ["Go back", "Restart"],
        };
        answers.map(|answer| t(answer, &[]))
    }
}
