use os_core::answers::Field;
use os_core::desk::{Desk, Page, Wrong};
use os_core::disks::size;
use os_core::progress::{Mark, Progress};
use os_core::report::{Erased, Graphics, Shown};
use os_core::rows::{Act, Button, Entry, Row};
use solanum_common::status::Status;
use solanum_common::words::t;

const LAST: usize = 8;
const AFTER: usize = 2;

pub type Said = (Status, String);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leaf {
    #[default]
    First,
    Erase,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Id {
    Heading(usize),
    Words(usize),
    Mark(usize),
    Refused(String),
    Fact(String),
    Step(usize),
    Tail,
    Key,
    Erased,
    Field(Field),
    Answer(String),
    Act(Act),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Heading(String, Option<Button>),
    Words(String),
    Mark(Status, String),
    Disk(Button, String),
    Refused(String, String),
    Answer(Button),
    Fact(String, String),
    Entry(Entry, Option<Said>),
    Button(Button),
    Step(Mark, Option<u64>),
    Tail,
    Key(String),
    Erased(Erased, String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Back,
    On,
    Act(Button),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Foot {
    pub left: Vec<Press>,
    pub right: Vec<Press>,
    pub main: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub title: String,
    pub place: String,
    pub lead: Vec<String>,
    pub grave: bool,
    pub body: Vec<(Id, Item)>,
    pub says: Option<Said>,
    pub done: Option<f64>,
    pub foot: Foot,
}

fn own(page: Page) -> Option<&'static str> {
    match page {
        Page::You => Some(
            "You log in with this account, and it looks after the computer: sudo asks for its password.",
        ),
        Page::Time => Some("The clock follows it. You can change it later, in Settings."),
        Page::Review => Some("Choose a line to change it. Nothing has been erased yet."),
        Page::Installing => {
            Some("It takes a few minutes. Leave the stick in, and the computer on.")
        }
        _ => None,
    }
}

fn twin(disk: &Shown, all: &[Shown]) -> bool {
    let same = |other: &Shown| other.title == disk.title && other.size == disk.size;
    all.iter().filter(|other| same(other)).count() > 1
}

fn about(disk: &Shown, all: &[Shown]) -> String {
    let mut parts = vec![size(disk.size), disk.name.clone()];
    if disk.external {
        parts.push(t("external", &[]));
    }
    parts.push(match disk.encrypted {
        true => t("%s, encrypted", &[&disk.holds]),
        false => disk.holds.clone(),
    });
    if twin(disk, all) && !disk.serial.is_empty() {
        parts.push(t("serial %s", &[&disk.serial]));
    }
    parts.join(" · ")
}

fn refused(disk: &Shown) -> (Id, Item) {
    let why: Vec<&str> = disk.refusals.iter().map(|why| why.words.as_str()).collect();
    let about = format!("{} · {}. {}", size(disk.size), disk.name, why.join(". "));
    let id = Id::Refused(disk.path.clone());
    (id, Item::Refused(disk.title.clone(), about))
}

fn fact(label: &str, value: String) -> (Id, Item) {
    let label = t(label, &[]);
    (Id::Fact(label.clone()), Item::Fact(label, value))
}

fn graphics(graphics: &Graphics) -> [(Id, Item); 2] {
    let cards = match graphics.cards.is_empty() {
        true => t("None found", &[]),
        false => graphics.cards.join(", "),
    };
    [
        fact("Graphics", cards),
        fact("Driver", graphics.words.clone()),
    ]
}

fn ended(text: String) -> String {
    match text.ends_with(['.', '?', '!']) {
        true => text,
        false => format!("{text}."),
    }
}

fn first_start(desk: &Desk) -> [(Id, Item); 3] {
    let user = &desk.wishes().user;
    [
        fact(
            "First",
            t(
                "Restart, and take the stick out once the screen goes dark",
                &[],
            ),
        ),
        fact("Then", t("Type your disk password", &[])),
        fact("Last", t("Log in as %s", &[user])),
    ]
}

fn typed_back(typed: &str, status: Status, text: String) -> Option<Said> {
    match status {
        Status::Pass => Some((status, text)),
        _ if typed.trim().chars().count() >= LAST => Some((Status::Warn, text)),
        _ => None,
    }
}

struct Sorter<'a> {
    desk: &'a Desk,
    leaf: Leaf,
    fault: Option<&'a Wrong>,
    counts: [usize; 3],
    buttons: Vec<Button>,
    sheet: Sheet,
}

impl Sorter<'_> {
    fn add(&mut self, id: Id, item: Item) {
        self.sheet.body.push((id, item));
    }

    fn next(&mut self, kind: usize) -> usize {
        self.counts[kind] += 1;
        self.counts[kind] - 1
    }

    fn begun(&self) -> bool {
        !(self.sheet.body.is_empty() && self.buttons.is_empty())
    }

    fn row(&mut self, row: Row) {
        match row {
            Row::Gap | Row::Bar(_) => {}
            Row::Heading(text) => self.heading(text, None),
            Row::Words(text) => self.words(text),
            Row::Fact(..) => self.graphics(),
            Row::Key(_) => self.key(),
            Row::Mark(status, text) => self.mark(status, text),
            Row::Entry(entry) => self.entry(entry),
            Row::Button(button) => self.button(button),
        }
    }

    fn heading(&mut self, text: String, button: Option<Button>) {
        let at = self.next(0);
        self.add(Id::Heading(at), Item::Heading(text, button));
        if self.desk.page == Page::Disk {
            let disks = self.desk.disks().iter();
            let left_out = disks.filter(|disk| !disk.refusals.is_empty());
            self.sheet.body.extend(left_out.map(refused));
        }
    }

    fn words(&mut self, text: String) {
        match self.desk.page {
            Page::Review => self.graphics(),
            _ if !self.begun() => self.sheet.lead.push(ended(text)),
            Page::Disk => {}
            _ => {
                let at = self.next(1);
                self.add(Id::Words(at), Item::Words(text));
            }
        }
    }

    fn graphics(&mut self) {
        let body = &self.sheet.body;
        let there = body.iter().any(|(id, _)| matches!(id, Id::Fact(_)));
        let report = self.desk.report.as_ref();
        if let Some(report) = report.filter(|_| !there && self.leaf == Leaf::First) {
            self.sheet.body.extend(graphics(&report.graphics));
        }
    }

    fn key(&mut self) {
        let there = self.sheet.body.iter().any(|(id, _)| *id == Id::Key);
        if let Some(key) = self.desk.progress.key().filter(|_| !there) {
            self.add(Id::Key, Item::Key(key.to_string()));
        }
    }

    fn mark(&mut self, status: Status, text: String) {
        if let Some((_, Item::Entry(entry, said))) = self.sheet.body.last_mut() {
            if entry.field == Field::Back {
                *said = typed_back(self.desk.typed_in(Field::Back), status, text);
                return;
            }
        }
        let picked = !self.desk.wishes().disk.is_empty();
        match self.desk.page {
            _ if status == Status::Running => self.sheet.says = Some((status, text)),
            Page::Done | Page::Stopped if self.sheet.lead.is_empty() => {
                self.sheet.lead.push(ended(text));
            }
            Page::Disk if picked => {
                self.sheet.says.get_or_insert((status, text));
            }
            Page::Review if status == Status::Warn => self.erased(text),
            Page::Review if self.leaf == Leaf::Erase => {}
            _ => {
                let at = self.next(2);
                self.add(Id::Mark(at), Item::Mark(status, text));
            }
        }
    }

    fn erased(&mut self, text: String) {
        let desk = self.desk;
        let erases = desk
            .report
            .as_ref()
            .and_then(|report| report.erases.as_ref());
        let shown = desk.picked().zip(erases);
        if let Some((disk, erases)) = shown.filter(|_| self.leaf == Leaf::Erase) {
            self.sheet.lead = vec![
                ended(text),
                t("It can't be undone. SolanumOS takes its place.", &[]),
            ];
            self.sheet.grave = true;
            let item = Item::Erased(
                erases.clone(),
                disk.title.clone(),
                about(disk, desk.disks()),
            );
            self.add(Id::Erased, item);
        }
    }

    fn entry(&mut self, entry: Entry) {
        let last = entry.field == Field::Typed;
        if self.desk.page == Page::Review && last != (self.leaf == Leaf::Erase) {
            return;
        }
        if entry.field == Field::Key {
            self.heading(t("If you forget it", &[]), None);
        }
        let fault = self.fault.filter(|wrong| wrong.field == Some(entry.field));
        let said = fault.map(|wrong| (Status::Warn, wrong.words.clone()));
        self.add(Id::Field(entry.field), Item::Entry(entry, said));
    }

    fn button(&mut self, button: Button) {
        let (first, id) = (self.leaf == Leaf::First, Id::Act(button.act.clone()));
        match &button.act {
            Act::Pick(path) => {
                let shown = self.desk.disks().iter().find(|disk| disk.path == *path);
                if let Some(shown) = shown {
                    let named = Button {
                        label: shown.title.clone(),
                        ..button
                    };
                    self.add(id, Item::Disk(named, about(shown, self.desk.disks())));
                }
            }
            Act::Look if self.desk.page == Page::Disk => {
                let at = self.next(0);
                let heading = Item::Heading(t("Disks", &[]), Some(button));
                self.sheet.body.insert(0, (Id::Heading(at), heading));
            }
            Act::Open(_) if first => {
                self.add(Id::Answer(button.label.clone()), Item::Answer(button));
            }
            Act::SaveKey => self.add(id, Item::Button(button)),
            Act::SaveLog | Act::ShowLog if self.desk.page == Page::Stopped => {
                let there = self
                    .sheet
                    .body
                    .iter()
                    .any(|(id, _)| *id == Id::Act(Act::SaveLog));
                if !there {
                    self.heading(t("What happened", &[]), None);
                }
                self.add(id, Item::Button(button));
            }
            Act::Open(_) | Act::ShowCode => {}
            Act::Firmware => self.buttons.push(Button {
                label: t("Restart into firmware", &[]),
                ..button
            }),
            Act::Install if first => {}
            _ => self.buttons.push(button),
        }
    }
}

fn passed(progress: &Progress) -> usize {
    let passed = |mark: &&Mark| !matches!(mark.status, Status::NotRun | Status::Running);
    progress.marks.iter().filter(passed).count()
}

fn step(progress: &Progress) -> String {
    let running = progress.running().map(|at| at + 1);
    let (at, all) = (
        running.unwrap_or_else(|| passed(progress)),
        progress.marks.len(),
    );
    match at {
        0 => String::new(),
        at => t("Step %d of %d", &[&at, &all]),
    }
}

fn place(desk: &Desk, leaf: Leaf) -> String {
    let Some((at, all)) = desk.page.place() else {
        return match desk.page {
            Page::Done => String::new(),
            _ => step(&desk.progress),
        };
    };
    match desk.reviewing {
        true => t("Opened from the review", &[]),
        false => {
            let at = at + usize::from(leaf == Leaf::Erase);
            t("%d of %d", &[&at, &(all + 1)])
        }
    }
}

fn weight(page: Page, act: &Act) -> usize {
    match act {
        Act::Install | Act::Again => 4,
        Act::Firmware => 3,
        Act::Restart if page == Page::Welcome => 3,
        Act::Next => 2,
        Act::Restart => 1,
        _ => 0,
    }
}

fn leaves(page: Page, act: &Act) -> bool {
    match page {
        Page::Welcome | Page::Stopped => *act == Act::Restart,
        Page::Installing => *act == Act::Stop,
        _ => false,
    }
}

impl Foot {
    fn of(page: Page, mut buttons: Vec<Button>) -> Foot {
        let mut left = Vec::new();
        if page.place().is_some_and(|(at, _)| at > 1) {
            left.push(Press::Back);
        }
        let leaving = buttons.iter().rposition(|one| leaves(page, &one.act));
        left.extend(leaving.map(|at| Press::Act(buttons.remove(at))));
        buttons.sort_by_key(|button| weight(page, &button.act));
        let main = buttons
            .last()
            .is_some_and(|last| weight(page, &last.act) > 0);
        Foot {
            left,
            right: buttons.into_iter().map(Press::Act).collect(),
            main,
        }
    }

    pub fn all(&self) -> impl Iterator<Item = &Press> {
        self.left.iter().chain(&self.right)
    }

    pub fn main(&self) -> Option<&Press> {
        self.right.last().filter(|_| self.main)
    }
}

impl Press {
    pub fn label(&self) -> String {
        match self {
            Press::Back => t("Go back", &[]),
            Press::On => t("Next", &[]),
            Press::Act(button) => button.label.clone(),
        }
    }

    pub fn help(&self) -> String {
        match self {
            Press::Back => String::new(),
            Press::On => t("The next page erases the disk, once you type its name", &[]),
            Press::Act(button) => button.off.clone().unwrap_or_else(|| button.help.clone()),
        }
    }

    pub fn aside(&self) -> String {
        match self {
            Press::Act(button) if matches!(button.act, Act::Next | Act::ShowLog) => String::new(),
            _ => self.help(),
        }
    }

    pub fn on(&self) -> bool {
        match self {
            Press::Back | Press::On => true,
            Press::Act(button) => button.off.is_none(),
        }
    }
}

fn whole(progress: &Progress) -> f64 {
    let passed = passed(progress) as f64;
    let part = progress.percent.filter(|_| progress.running().is_some());
    let part = part.unwrap_or(0).min(100) as f64 / 100.0;
    (passed + part) / progress.marks.len().max(1) as f64
}

impl Sorter<'_> {
    fn installing(&mut self) {
        let progress = &self.desk.progress;
        let running = progress.running();
        for (at, mark) in progress.marks.iter().enumerate() {
            let percent = progress.percent.filter(|_| running == Some(at));
            self.add(Id::Step(at), Item::Step(mark.clone(), percent));
        }
        self.add(Id::Tail, Item::Tail);
        self.sheet.done = Some(whole(progress));
        let rows = self.desk.rows();
        let steps = rows.len().saturating_sub(AFTER);
        rows.into_iter().skip(steps).for_each(|row| self.row(row));
    }

    fn sorted(mut self) -> Sheet {
        let page = self.desk.page;
        let blocks = |(_, item): &(Id, Item)| matches!(item, Item::Mark(Status::Fail, _));
        if page == Page::Welcome && self.sheet.body.iter().any(blocks) {
            self.buttons.retain(|button| button.act != Act::Next);
            self.sheet.body.retain(blocks);
        }
        if page == Page::Done && self.desk.progress.key().is_none() {
            self.sheet.body.extend(first_start(self.desk));
        }
        let mut sheet = self.sheet;
        sheet.foot = Foot::of(page, self.buttons);
        if page == Page::Review && self.leaf == Leaf::First {
            sheet.foot.right.push(Press::On);
            sheet.foot.main = true;
        }
        if sheet.lead.is_empty() {
            sheet.lead.extend(own(page).map(|words| t(words, &[])));
        }
        if self.desk.looking && matches!(page, Page::Welcome | Page::Disk | Page::Review) {
            let words = t("Looking at this computer's disks", &[]);
            sheet.says.get_or_insert((Status::Running, words));
        }
        sheet
    }
}

impl Sheet {
    pub fn of(desk: &Desk, leaf: Leaf, fault: Option<&Wrong>) -> Sheet {
        let mut sorter = Sorter {
            desk,
            leaf,
            fault,
            counts: [0; 3],
            buttons: Vec::new(),
            sheet: Sheet {
                title: match leaf {
                    Leaf::First => desk.page.title(),
                    Leaf::Erase => t("Erase the disk", &[]),
                },
                place: place(desk, leaf),
                ..Sheet::default()
            },
        };
        match desk.page {
            Page::Installing => sorter.installing(),
            _ => desk.rows().into_iter().for_each(|row| sorter.row(row)),
        }
        sorter.sorted()
    }

    pub fn opening(&self) -> String {
        let mut said = vec![self.title.clone()];
        said.extend((!self.place.is_empty()).then(|| self.place.clone()));
        said.extend(self.lead.iter().cloned());
        said.extend(self.body.iter().filter_map(|(_, item)| match item {
            Item::Mark(_, text) | Item::Words(text) => Some(text.clone()),
            Item::Key(_) => Some(t("Your recovery key", &[])),
            Item::Answer(button) => Some(format!("{}: {}", button.label, button.value)),
            Item::Fact(label, value) => Some(format!("{label}: {value}")),
            _ => None,
        }));
        let whole = |text: String| text.trim_end_matches('.').to_string();
        said.into_iter().map(whole).collect::<Vec<_>>().join(". ")
    }
}
