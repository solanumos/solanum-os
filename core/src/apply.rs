use std::collections::BTreeSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use solanum_common::events::{Event, Kind};
use solanum_common::run::Output;
use solanum_common::words::t;

use crate::answers::Wishes;
use crate::bootimage::{self, Image, Lock, Needs, Problem};
use crate::commands::{self, Command, DRIVER_STAYS, Gone, NAME_STAYS, TARGET};
use crate::disks::{Device, Refusal};
use crate::facts;
use crate::hands::{Erase, Face, Hands};
use crate::holds::Sits;
use crate::keymap::{self, Keymap};
use crate::layout::MAPPER;
use crate::live::Block;
use crate::log::{FOLDER, Log, PACKED};
use crate::paint;
use crate::plan::{Plan, Same, Step, Work};
use crate::recovery;
use crate::report::{Report, report};
use crate::request::Request;
use crate::texts;

pub const DONE: u8 = 0;
pub const FAILED: u8 = 1;
pub const REFUSED: u8 = 2;
pub const STOPPED: u8 = 130;
pub const KEY: &str = "recovery-key";
pub const LOG: &str = "log";
pub const DISK: &str = "disk";
const WHOLE: u64 = 100;
const PLYMOUTH: &str = "/etc/plymouth/plymouthd.conf";

pub struct Places {
    pub folder: PathBuf,
    pub packed: PathBuf,
}

enum Halt {
    Stopped,
    Failed(String),
}

type Done = Result<(), Halt>;

struct Ready {
    plan: Plan,
    picked: Device,
    keymap: Keymap,
}

struct Install<'a> {
    request: &'a Request,
    hands: &'a mut dyn Hands,
    face: &'a mut dyn Face,
    log: Log,
    picked: Device,
    keymap: Keymap,
    title: String,
    key: String,
    order: Option<String>,
    packages: Option<BTreeSet<String>>,
    touched: bool,
    released: bool,
    erase: Erase,
    open: Vec<Command>,
}

impl From<String> for Halt {
    fn from(why: String) -> Halt {
        Halt::Failed(why)
    }
}

impl Default for Places {
    fn default() -> Places {
        Places {
            folder: PathBuf::from(FOLDER),
            packed: PathBuf::from(PACKED),
        }
    }
}

fn first(report: &Report) -> String {
    let all = [&report.blocks, &report.refusals, &report.faults];
    let mut found = all.into_iter().flatten().map(|said| said.words.clone());
    found
        .next()
        .unwrap_or_else(|| t("The disk can't take the system", &[]))
}

fn named(wishes: &Wishes, typed: &str) -> bool {
    !typed.is_empty() && wishes.disk.strip_prefix("/dev/") == Some(typed)
}

fn typed_on(request: &Request, hands: &mut dyn Hands) -> Result<Keymap, String> {
    let answers = &request.answers;
    let keymap = keymap::of(hands, &answers.wishes.keyboard)?;
    match keymap.lacks(&answers.password) {
        Some(letter) => Err(keymap::untypable(letter)),
        None => Ok(keymap),
    }
}

fn ready(request: &Request, hands: &mut dyn Hands) -> Result<Ready, String> {
    let wishes = &request.answers.wishes;
    if !named(wishes, &request.typed) {
        let differs = "The name you typed isn't the disk's. Type it as it's shown, such as %s";
        let shown = wishes.disk.strip_prefix("/dev/").unwrap_or("nvme0n1");
        return Err(t(differs, &[&shown]));
    }
    if let Some(fault) = request.answers.fault() {
        return Err(fault.words);
    }
    let seen = hands.look(wishes)?;
    let report = report(wishes, &seen, &hands.ids()?);
    let programs = report.plan.as_ref().map(Plan::programs);
    let missing = hands.missing(&programs.unwrap_or_default());
    let report = report.lacking(&missing);
    let why = first(&report);
    let picked = seen.disks.find(&wishes.disk, &wishes.disk_id);
    let picked = picked.map_err(|lost| lost.words())?.clone();
    match report.plan {
        Some(plan) if report.ready && picked.short() == request.typed => Ok(Ready {
            plan,
            picked,
            keymap: typed_on(request, hands)?,
        }),
        _ => Err(why),
    }
}

pub fn apply(request: &Request, hands: &mut dyn Hands, face: &mut dyn Face, places: &Places) -> u8 {
    let secrets = [&request.answers.password, &request.answers.secret];
    let begun = ready(request, hands).and_then(|ready| {
        let _ = fs::remove_file(&places.packed);
        let log = Log::begin(&places.folder, &secrets.map(String::as_str))?;
        Ok((ready, log))
    });
    let (ready, log) = match begun {
        Ok(begun) => begun,
        Err(why) => {
            let why = match hands.stick_gone() {
                true => Block::Gone.words(),
                false => why,
            };
            face.say(&Event::new(Kind::Fail, &why));
            return REFUSED;
        }
    };
    let mut install = Install {
        request,
        hands,
        face,
        log,
        picked: ready.picked,
        keymap: ready.keymap,
        title: String::new(),
        key: String::new(),
        order: None,
        packages: None,
        touched: false,
        released: false,
        erase: Erase::No,
        open: Vec::new(),
    };
    install.whole(&ready.plan, places)
}

fn last_words(command: &Command, output: &Output) -> String {
    let (errors, text) = (output.errors(), output.text());
    let said = match errors.trim().is_empty() && !command.shows_key {
        true => text.trim(),
        false => errors.trim(),
    };
    let last = said.lines().last().unwrap_or_default().trim();
    let event = Event::parse(last).map(|event| event.text);
    event.unwrap_or_else(|| last.to_string())
}

fn reason(command: &Command, output: &Output) -> String {
    let program = command.runs().rsplit('/').next().unwrap_or_default();
    let ended = match output.code {
        _ if output.timed_out => t("%s took longer than its time limit", &[&program]),
        Some(code) => t("%s ended with code %d", &[&program, &code]),
        None => t("%s was ended by a signal", &[&program]),
    };
    match last_words(command, output) {
        last if last.is_empty() => ended,
        last => format!("{ended}: {last}"),
    }
}

fn closing(step: &Step) -> Vec<Command> {
    let undo = step.undo.iter().filter_map(|work| match work {
        Work::Run(command) => Some(command.clone()),
        _ => None,
    });
    undo.collect()
}

fn broke() -> Done {
    let words = "The installer itself failed at this step";
    Err(Halt::Failed(t(words, &[])))
}

impl Install<'_> {
    fn whole(&mut self, plan: &Plan, places: &Places) -> u8 {
        facts::before(self.request, self.hands, &mut self.log);
        let total = plan.steps.len();
        for (at, step) in plan.steps.iter().enumerate() {
            self.opens(closing(step));
            let Err(halt) = self.step(step, total) else {
                continue;
            };
            let code = self.halted(step, halt);
            self.undo(&plan.steps[..=at]);
            self.closed();
            self.left();
            self.pack(places);
            return code;
        }
        self.closed();
        self.finished()
    }

    fn opens(&mut self, undo: Vec<Command>) {
        self.open.extend(undo);
        self.hands.if_it_breaks(&self.open, self.erase);
    }

    fn closed(&mut self) {
        self.open.clear();
        self.opens(Vec::new());
    }

    fn say(&mut self, kind: Kind, text: &str, items: &[&str]) {
        self.face.say(&Event::new(kind, text).with(items));
    }

    fn told(&mut self, kind: Kind, text: &str) {
        let text = self.log.line(text);
        self.say(kind, &text, &[]);
    }

    fn step(&mut self, step: &Step, total: usize) -> Done {
        let (number, all) = (step.number.to_string(), total.to_string());
        self.title = step.title.clone();
        self.log.line("");
        self.log
            .line(&format!("== {number} of {all}: {}", step.title));
        self.say(Kind::Busy, &step.title, &[&number, &all]);
        if step.work.is_empty() {
            self.log.line("nothing to do");
            self.say(Kind::Skip, &step.title, &[&number]);
            return Ok(());
        }
        let last = step.number == total;
        let work = AssertUnwindSafe(|| self.each(&step.work, last));
        let done = catch_unwind(work).unwrap_or_else(|_| broke());
        match (done, &step.without) {
            (Ok(()), _) => {
                self.say(Kind::Ok, &step.title, &[&number]);
                Ok(())
            }
            (Err(Halt::Failed(why)), Some(without)) => {
                self.log.line(&why);
                self.go_on(&step.instead);
                self.say(Kind::Warn, &step.title, &[&number]);
                self.told(Kind::Note, without);
                Ok(())
            }
            (Err(halt), _) => Err(halt),
        }
    }

    fn each(&mut self, work: &[Work], last: bool) -> Done {
        for one in work {
            if !last && self.face.stopped() {
                return Err(Halt::Stopped);
            }
            self.one(one)?;
        }
        Ok(())
    }

    fn go_on(&mut self, work: &[Work]) {
        for one in work {
            let done = catch_unwind(AssertUnwindSafe(|| self.one(one)));
            if let Err(Halt::Failed(why)) = done.unwrap_or_else(|_| broke()) {
                self.told(Kind::Note, &why);
            }
        }
    }

    fn undo(&mut self, begun: &[Step]) {
        self.log.line("");
        self.log
            .line("== taking back what this install mounted and opened");
        for step in begun.iter().rev() {
            self.go_on(&step.undo);
        }
    }

    fn one(&mut self, work: &Work) -> Done {
        match work {
            Work::Run(command) => return self.command(command),
            Work::SameDisk(same) => return self.same(same),
            Work::LetGo { disk, held, run } => return self.let_go(disk, held, run),
            Work::Unused { path } => {
                let used = |error| t("Something still uses %s: %s", &[path, &error]);
                self.hands.free(path).map_err(used)?;
            }
            Work::Name { disk, root, run } => return self.name(disk, root, run),
            Work::BootImage { .. } => return self.boot_image(work),
            Work::KeepBootOrder => self.keep_order()?,
            Work::PutBootOrderBack => return self.order_back(),
            Work::KeepPackages => self.packages = Some(self.installed()?),
            Work::TakePackagesOut => return self.take_out(),
            Work::KeepLog { folder } => self.keep_log(folder)?,
            _ => self.file(work)?,
        }
        Ok(())
    }

    fn file(&mut self, work: &Work) -> Result<(), String> {
        match work {
            Work::Write { path, mode, text } => {
                self.log.line(&format!("write {path}"));
                self.hands.write(path, text, *mode)
            }
            Work::Link { path, to } => {
                self.log.line(&format!("link {path} to {to}"));
                self.hands.link(path, to)
            }
            Work::Remove { folder, start } => {
                self.log.line(&format!("remove {folder}/{start}*"));
                self.hands.remove(folder, start)
            }
            Work::TurnOn { path, line } => self.changed(path, line, texts::with_language),
            Work::Set { path, line } => self.changed(path, line, texts::with_setting),
            _ => Ok(()),
        }
    }

    fn changed(
        &mut self,
        path: &str,
        line: &str,
        with: fn(&str, &str) -> String,
    ) -> Result<(), String> {
        self.log.line(&format!("put '{line}' in {path}"));
        let text = self.hands.read(path)?;
        self.hands.write(path, &with(&text, line), 0o644)
    }

    fn same(&mut self, same: &Same) -> Done {
        let closed = |error| t("Can't open %s: %s", &[&same.path, &error]);
        self.hands.pin(&same.path).map_err(closed)?;
        let wishes = &self.request.answers.wishes;
        let seen = self.hands.look(wishes)?;
        let found = seen.disks.find(&same.path, &same.id);
        let found = found.map_err(|lost| lost.words())?;
        let mut why = seen.disks.refusals(found);
        why.extend(seen.picked.iter().cloned());
        if !same.is(found) || (!self.touched && *found != self.picked) {
            why.insert(0, Refusal::Changed);
        }
        if let Some(refusal) = why.first() {
            return Err(Halt::Failed(refusal.words()));
        }
        self.log.line(&format!(
            "{} is still the disk you picked, by its name, its WWN or serial and its size",
            same.path
        ));
        Ok(())
    }

    fn let_go(&mut self, disk: &str, held: &Gone, run: &Command) -> Done {
        match self.hands.holds().sits(held, disk) {
            Sits::Here => {
                self.command(run)?;
                self.released = true;
                Ok(())
            }
            Sits::Nowhere => {
                self.log.line(&format!("not needed: {run}"));
                Ok(())
            }
            Sits::Elsewhere => {
                let (Gone::Mount(what) | Gone::Device(what)) = held;
                let moved = "%s isn't on the disk you picked any more, so it stays as it is";
                Err(Halt::Failed(t(moved, &[what])))
            }
        }
    }

    fn name(&mut self, same: &Same, root: &str, run: &Command) -> Done {
        let seen = self.hands.look(&self.request.answers.wishes);
        let holds = seen.is_ok_and(|seen| {
            let found = seen.disks.find(&same.path, &same.id);
            found.is_ok_and(|disk| same.is(disk) && disk.unfinished(root))
        });
        if holds {
            return self.command(run);
        }
        self.told(Kind::Note, &t(NAME_STAYS, &[]));
        Ok(())
    }

    fn gone(&mut self, gone: &Gone) -> bool {
        match gone {
            Gone::Mount(place) => !self.hands.mounted(place),
            Gone::Device(device) => !self.hands.there(device),
        }
    }

    fn command(&mut self, command: &Command) -> Done {
        if let Some(gone) = &command.fine_once_gone {
            if self.gone(gone) {
                self.log.line(&format!("not needed: {command}"));
                return Ok(());
            }
        }
        let why = match self.ran(command, true) {
            Ok(output) if output.ok() => {
                if command.erases() {
                    self.erase = Erase::Done;
                    self.opens(Vec::new());
                }
                return self.showed(command, &output);
            }
            Ok(output) => reason(command, &output),
            Err(why) => why,
        };
        self.log.line(&why);
        if let Some(gone) = &command.fine_once_gone {
            if self.gone(gone) {
                return Ok(());
            }
        }
        if let Some(other) = &command.otherwise {
            self.told(Kind::Note, &other.words);
            return self.command(&other.run);
        }
        match &command.may_fail {
            Some(words) => {
                self.told(Kind::Note, words);
                Ok(())
            }
            None => Err(Halt::Failed(command.fails_as.clone().unwrap_or(why))),
        }
    }

    fn showed(&mut self, command: &Command, output: &Output) -> Done {
        if !command.shows_key {
            return Ok(());
        }
        let text = output.text();
        let Some(key) = recovery::found(&text) else {
            let silent = "%s ended well and showed no recovery key";
            return Err(Halt::Failed(t(silent, &[&command.program])));
        };
        self.key = key.to_string();
        Ok(())
    }

    fn ran(&mut self, command: &Command, aloud: bool) -> Result<Output, String> {
        self.touched = true;
        if command.erases() {
            self.erase = Erase::Begun;
            self.opens(Vec::new());
        }
        self.log.line(&format!("$ {command}"));
        if let Some(words) = &command.tells {
            self.told(Kind::Log, words);
        }
        let answers = &self.request.answers;
        let input = command.input.map(|secret| secret.input(answers, &self.key));
        let (log, face, title) = (&mut self.log, &mut *self.face, &self.title);
        let mut heard = |line: &str| {
            let counted = line.trim().parse::<u64>().ok().filter(|_| command.counts);
            match counted {
                Some(percent) => face.say(&Event::progress(title, percent, WHOLE)),
                None if aloud && !command.shows_key => {
                    let line = log.line(line);
                    face.say(&Event::new(Kind::Log, &line));
                }
                None => {}
            }
        };
        self.hands.run(command, input.transpose()?, &mut heard)
    }

    fn boot_image(&mut self, work: &Work) -> Done {
        let Work::BootImage {
            release,
            mapper,
            uuid,
            image,
            keyboard,
        } = work
        else {
            return Ok(());
        };
        let place = Path::new(image);
        let mut read = |look: bootimage::Look| self.ran(&commands::within(&look(place)), false);
        let (listed, table) = (read(bootimage::list)?, read(bootimage::crypttab)?);
        let needs = Needs {
            release: release.clone(),
            modules: self.hands.modules(release, uuid)?,
            lock: Some(Lock {
                mapper: mapper.clone(),
                uuid: uuid.clone(),
                tpm: false,
            }),
        };
        let read = Image::read(&listed, &table);
        let settings = self
            .hands
            .read(&format!("{TARGET}{PLYMOUTH}"))
            .unwrap_or_default();
        let mut problems = read.problems(&needs);
        problems.extend(read.without(paint::asked(&settings)));
        problems.extend(self.keyboard(place, &listed.text(), keyboard)?);
        if problems.is_empty() {
            let modules = needs.modules.join(", ");
            self.log.line(&format!(
                "{image} has all it needs to start, with {modules}"
            ));
            return Ok(());
        }
        Err(Halt::Failed(bootimage::lacks(release, &problems)))
    }

    fn keyboard(
        &mut self,
        image: &Path,
        listing: &str,
        keyboard: &str,
    ) -> Result<Vec<Problem>, String> {
        let wanted = self.keymap.clone();
        let mut file =
            |name: &str| self.ran(&commands::within(&bootimage::file(image, name)), false);
        keymap::judged(listing, keyboard, &wanted, &mut file)
    }

    fn keep_order(&mut self) -> Result<(), String> {
        let output = self.ran(&commands::read_boot_order(), true)?;
        self.order = commands::boot_order(&output.text());
        let back = self.order.as_deref().map(commands::put_boot_order_back);
        self.opens(back.flatten().into_iter().collect());
        Ok(())
    }

    fn order_back(&mut self) -> Done {
        let order = self.order.take();
        let back = order.as_deref().and_then(commands::put_boot_order_back);
        match back {
            Some(command) => self.command(&command),
            None => Ok(()),
        }
    }

    fn installed(&mut self) -> Result<BTreeSet<String>, String> {
        let command = commands::packages_now();
        let output = self.ran(&command, false)?;
        match output.ok() {
            true => Ok(commands::packages(&output.text())),
            false => Err(reason(&command, &output)),
        }
    }

    fn take_out(&mut self) -> Done {
        let Some(before) = self.packages.take() else {
            return Ok(());
        };
        let now = match self.installed() {
            Ok(now) => now,
            Err(why) => {
                self.log.line(&why);
                self.told(Kind::Note, &t(DRIVER_STAYS, &[]));
                return Ok(());
            }
        };
        let added: Vec<&str> = now.difference(&before).map(String::as_str).collect();
        match added.is_empty() {
            true => Ok(()),
            false => self.command(&commands::take_out(&added)),
        }
    }

    fn keep_log(&mut self, folder: &str) -> Result<(), String> {
        facts::after(self.hands, &mut self.log);
        if let Some(why) = self.log.broken() {
            return Err(why);
        }
        self.log
            .line("this copy ends here: the last step closes the new system");
        self.hands.keep(self.log.folder(), folder)
    }

    fn halted(&mut self, step: &Step, halt: Halt) -> u8 {
        let number = step.number.to_string();
        let (code, words) = match halt {
            Halt::Stopped => {
                self.say(Kind::Skip, &step.title, &[&number]);
                (
                    STOPPED,
                    "The install was stopped, and nothing after the step it was on ran",
                )
            }
            Halt::Failed(why) => {
                self.say(Kind::Fail, &step.title, &[&number]);
                if self.hands.stick_gone() {
                    self.log.line(&why);
                    self.told(Kind::Note, &Block::Gone.words());
                } else {
                    self.told(Kind::Note, &why);
                }
                (
                    FAILED,
                    "The install stopped at the step that failed, and nothing after it ran",
                )
            }
        };
        self.told(Kind::Text, &t(words, &[]));
        code
    }

    fn pack(&mut self, places: &Places) {
        facts::after(self.hands, &mut self.log);
        match self.log.pack(&places.packed) {
            Ok(()) => {
                let packed = places.packed.to_string_lossy().into_owned();
                self.say(Kind::Result, LOG, &[&packed]);
            }
            Err(why) => self.told(Kind::Warn, &why),
        }
    }

    fn left(&mut self) {
        let (word, words) = match (self.erase, self.released) {
            (Erase::Done, _) => (
                "erased",
                "%s was erased, and the install on it isn't finished. You can install on it again",
            ),
            (Erase::Begun, _) => (
                "erasing",
                "The install stopped while it was erasing %s, so what was on it may be gone. You can install on it again",
            ),
            (Erase::No, true) => (
                "let-go",
                "Nothing on %s was erased. Some of what was mounted or opened from it isn't any more",
            ),
            (Erase::No, false) => ("untouched", "Nothing on %s was changed"),
        };
        self.say(Kind::Result, DISK, &[word]);
        let name = self.picked.name();
        self.told(Kind::Text, &t(words, &[&name]));
        self.still_open();
    }

    fn still_open(&mut self) {
        let open = format!("/dev/mapper/{MAPPER}");
        if self.hands.mounted(TARGET) || self.hands.there(&open) {
            let still = "Something still uses the new system, so its disk is still open. Choose Restart here, which closes it, and don't turn the computer off by its power button";
            self.told(Kind::Warn, &t(still, &[]));
        }
    }

    fn finished(&mut self) -> u8 {
        if !self.key.is_empty() {
            let key = std::mem::take(&mut self.key);
            self.say(Kind::Result, KEY, &[&key]);
        }
        let done = "SolanumOS is installed. Restart, take the USB stick out once the screen goes dark, and type your disk password";
        self.told(Kind::Text, &t(done, &[]));
        self.still_open();
        DONE
    }
}
