use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use solanum_common::words::t;

use crate::answers::Wishes;
use crate::disks::{Contents, Device, Disks, Refusal, free, root, size};
use crate::drivers::{self, Card, Driver};
use crate::groups::Volumes;
use crate::layout::Ids;
use crate::live::{self, Block, Live};
use crate::plan::{self, Machine, Plan};
use crate::table::Table;

pub const LONGEST: u64 = 1 << 16;

const ALONE: [&str; 2] = ["stick", "system"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub disks: Disks,
    pub picked: Vec<Refusal>,
    pub blocks: Vec<Block>,
    pub machine: Machine,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recorded {
    pub lsblk: String,
    pub sfdisk: Option<String>,
    pub pvs: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Said {
    pub why: String,
    pub words: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Shown {
    pub path: String,
    pub name: String,
    pub title: String,
    pub words: String,
    pub size: u64,
    pub id: String,
    pub serial: String,
    pub external: bool,
    pub encrypted: bool,
    pub contents: String,
    pub holds: String,
    pub refusals: Vec<Said>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Part {
    pub path: String,
    pub title: String,
    pub size: u64,
    pub words: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Erased {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub words: String,
    pub partitions: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Graphics {
    pub cards: Vec<String>,
    pub driver: String,
    pub words: String,
    pub packages: Vec<String>,
    pub free_offered: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Report {
    pub ready: bool,
    pub blocks: Vec<Said>,
    pub faults: Vec<Said>,
    pub refusals: Vec<Said>,
    pub disks: Vec<Shown>,
    pub erases: Option<Erased>,
    pub graphics: Graphics,
    #[serde(skip_deserializing)]
    pub plan: Option<Plan>,
}

fn said(why: &str, words: String) -> Said {
    Said {
        why: why.to_string(),
        words,
    }
}

fn refused(refusal: &Refusal) -> Said {
    said(refusal.word(), refusal.words())
}

pub fn read<T: DeserializeOwned>(request: &[u8]) -> Result<T, String> {
    serde_json::from_slice(request).map_err(|error| {
        let place = "it isn't the JSON of a request, at line %d, column %d";
        unread(&t(place, &[&error.line(), &error.column()]))
    })
}

pub fn unread(why: &dyn std::fmt::Display) -> String {
    t("The request can't be read: %s", &[why])
}

pub fn asked(from: impl Read) -> Result<Wishes, String> {
    let mut request = Vec::new();
    let taken = from.take(LONGEST + 1).read_to_end(&mut request);
    taken.map_err(|error| unread(&error))?;
    if request.len() as u64 > LONGEST {
        return Err(unread(&t("it's over %d bytes", &[&LONGEST])));
    }
    read(&request)
}

fn runnable(path: &Path) -> bool {
    let info = path.metadata();
    info.is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

pub fn missing(programs: &BTreeSet<String>, folders: &str) -> Vec<String> {
    let there = |program: &str| match program.starts_with('/') {
        true => runnable(Path::new(program)),
        false => std::env::split_paths(folders).any(|folder| runnable(&folder.join(program))),
    };
    let gone = programs.iter().filter(|program| !there(program));
    gone.cloned().collect()
}

pub fn live(wishes: &Wishes, folders: &str) -> Result<Report, String> {
    let seen = Seen::read(wishes)?;
    let report = report(wishes, &seen, &Ids::fresh()?);
    let programs = report.plan.as_ref().map(Plan::programs);
    Ok(report.lacking(&missing(&programs.unwrap_or_default(), folders)))
}

fn table_refusal(disk: &Device, table: Result<Option<Table>, String>) -> Option<Refusal> {
    match table {
        Ok(Some(table)) if table.hollow(disk) => {
            let why = "its partition table is broken. Clear it in another system first, or pick another disk";
            Some(Refusal::Unread(t(why, &[])))
        }
        Ok(Some(table)) if !table.is_of(disk) => Some(Refusal::Changed),
        Ok(_) => None,
        Err(why) => Some(Refusal::Unread(why)),
    }
}

pub fn busy(disk: &Device, opens: impl Fn(&str) -> io::Result<()>) -> Option<Refusal> {
    let unused = |each: &&Device| each.mounts.is_empty() && each.children.is_empty();
    let mut quiet: Vec<&Device> = disk.all().into_iter().filter(unused).collect();
    if disk.idle() && !disk.children.is_empty() {
        quiet.push(disk);
    }
    quiet.into_iter().find_map(|each| {
        let error = opens(&each.path).err()?;
        Some(match error.raw_os_error() {
            Some(libc::EBUSY) => Refusal::Busy(each.short().to_string()),
            _ => Refusal::Unread(error.to_string()),
        })
    })
}

impl Seen {
    pub fn read(wishes: &Wishes) -> Result<Seen, String> {
        let disks = Disks::read()?;
        let mut picked = Vec::new();
        if let Some(disk) = disks
            .find(&wishes.disk, &wishes.disk_id)
            .ok()
            .filter(|_| root())
        {
            picked.extend(table_refusal(disk, Table::read(&disk.path)));
            picked.extend(busy(disk, free));
        }
        Ok(Seen {
            disks,
            picked,
            blocks: live::blocks(),
            machine: Machine::read()?,
        })
    }

    pub fn recorded(
        wishes: &Wishes,
        listings: &Recorded,
        live: Live,
        machine: Machine,
    ) -> Result<Seen, String> {
        let mut disks = Disks::parse(&listings.lsblk, live)?;
        if let Some(report) = &listings.pvs {
            disks.volumes = Volumes::parse(report);
        }
        let mut picked = Vec::new();
        let sfdisk = listings.sfdisk.as_deref();
        if let (Some(dump), Ok(disk)) = (sfdisk, disks.find(&wishes.disk, &wishes.disk_id)) {
            picked.extend(table_refusal(disk, Table::parse(dump).map(Some)));
        }
        Ok(Seen {
            disks,
            picked,
            blocks: Vec::new(),
            machine,
        })
    }
}

fn shown(disks: &Disks, disk: &Device) -> Shown {
    let contents = disk.contents();
    Shown {
        path: disk.path.clone(),
        name: disk.short().to_string(),
        title: disk.title(),
        words: disk.name(),
        size: disk.size,
        id: disk.id(),
        serial: disk.serial.clone(),
        external: disk.external(),
        encrypted: disk.encrypted(),
        contents: contents.word().to_string(),
        holds: contents.words(),
        refusals: disks.refusals(disk).iter().map(refused).collect(),
    }
}

fn part(part: &Device) -> Part {
    let title = match (part.part_name.as_str(), part.system.as_str()) {
        ("", "") => t("Nothing the installer knows", &[]),
        ("", system) => system.to_string(),
        (name, "") => t("named \"%s\"", &[&name]),
        (name, system) => t("%s, named \"%s\"", &[&system, &name]),
    };
    Part {
        path: part.path.clone(),
        size: part.size,
        words: format!("{} · {} · {title}", part.short(), size(part.size)),
        title,
    }
}

fn erased(disk: &Device) -> Erased {
    let words = match disk.contents() {
        Contents::Windows => "Installing erases Windows and everything else on %s",
        Contents::Linux => "Installing erases Linux and everything else on %s",
        _ => "Installing erases everything on %s",
    };
    Erased {
        path: disk.path.clone(),
        name: disk.short().to_string(),
        size: disk.size,
        words: t(words, &[&disk.name()]),
        partitions: disk.partitions().into_iter().map(part).collect(),
    }
}

fn driver_words(driver: Driver, offered: bool, machine: &Machine) -> String {
    let older = machine.cards.iter().find(|card| card.older());
    let version = machine.nvidia.as_deref().unwrap_or_default();
    match (driver, older) {
        (Driver::InImage, _) => t("Comes with the system", &[]),
        (Driver::Nvidia, _) if version.is_empty() => t("NVIDIA's own", &[]),
        (Driver::Nvidia, _) if drivers::two_makers(&machine.cards) => t(
            "NVIDIA's own, %s. The desktop runs on the card the screen is on, and NVIDIA's sleeps while nothing uses it",
            &[&version],
        ),
        (Driver::Nvidia, _) => t("NVIDIA's own, %s", &[&version]),
        (Driver::Nouveau, _) if offered => t("nouveau, the open-source driver", &[]),
        (Driver::Nouveau, Some(card)) => t(
            "nouveau, the open-source driver: NVIDIA's own is for the GTX 16 series and newer, and %s is older",
            &[&card.called()],
        ),
        (Driver::Nouveau, None) => t(
            "nouveau, the open-source driver: this stick has none of NVIDIA's for its kernel",
            &[],
        ),
    }
}

fn graphics(wishes: &Wishes, machine: &Machine) -> Graphics {
    let driver = machine.driver(wishes);
    let fits = drivers::driver(&machine.cards) == Driver::Nvidia;
    let offered = fits && machine.nvidia.is_some();
    Graphics {
        cards: machine.cards.iter().map(Card::called).collect(),
        driver: driver.word().to_string(),
        words: driver_words(driver, offered, machine),
        packages: driver
            .packages()
            .iter()
            .map(|name| name.to_string())
            .collect(),
        free_offered: offered,
    }
}

fn blocks(seen: &Seen) -> Vec<Said> {
    let found = seen.blocks.iter();
    let mut all: Vec<Said> = found.map(|each| said(each.word(), each.words())).collect();
    if !seen.machine.has_admins() {
        let words = "This stick's system has no group sudo, so nobody could look after the installed one, and nothing is erased";
        all.push(said("no-sudo", t(words, &[])));
    }
    all
}

pub fn report(wishes: &Wishes, seen: &Seen, ids: &Ids) -> Report {
    let disks = &seen.disks;
    let mut refusals = Vec::new();
    let mut picked = None;
    let nameless = |disk: &&&Device| disk.path == wishes.disk && disk.id().is_empty();
    if !wishes.disk.is_empty() {
        match disks.find(&wishes.disk, &wishes.disk_id) {
            Ok(disk) => {
                refusals.extend(disks.refusals(disk).iter().map(refused));
                refusals.extend(seen.picked.iter().map(refused));
                picked = Some(disk);
            }
            Err(lost) => match disks.all().iter().find(nameless) {
                Some(disk) => refusals.extend(disks.refusals(disk).iter().map(refused)),
                None => refusals.push(said(lost.word(), lost.words())),
            },
        }
    }
    let faults = wishes.faults();
    let blocks = blocks(seen);
    let ready = refusals.is_empty() && faults.is_empty() && blocks.is_empty();
    let taken = picked.filter(|_| refusals.is_empty());
    Report {
        ready: ready && taken.is_some(),
        blocks,
        faults: faults
            .into_iter()
            .map(|fault| said(fault.field.word(), fault.words))
            .collect(),
        refusals,
        disks: disks
            .all()
            .into_iter()
            .map(|disk| shown(disks, disk))
            .collect(),
        erases: taken.map(erased),
        graphics: graphics(wishes, &seen.machine),
        plan: taken
            .filter(|_| ready)
            .map(|disk| plan::whole(wishes, disk, &disks.holds, ids, &seen.machine)),
    }
}

impl Shown {
    pub fn why(&self) -> String {
        let alone = |said: &&Said| ALONE.contains(&said.why.as_str());
        let words = |said: &Said| said.words.clone();
        match self.refusals.iter().find(alone) {
            Some(said) => words(said),
            None => {
                let all: Vec<String> = self.refusals.iter().map(words).collect();
                all.join(". ")
            }
        }
    }
}

impl Report {
    pub fn lacking(mut self, programs: &[String]) -> Report {
        if !programs.is_empty() {
            let words = "This stick lacks what an install needs, so nothing is erased: %s";
            let lacks = t(words, &[&programs.join(", ")]);
            self.blocks.push(said("missing-programs", lacks));
            self.ready = false;
            self.plan = None;
        }
        self
    }

    pub fn print(&self) -> Result<(), String> {
        let failed = |why: &dyn std::fmt::Display| t("The plan can't be written: %s", &[why]);
        let json = serde_json::to_string(self).map_err(|error| failed(&error))?;
        let mut out = io::stdout().lock();
        let written = writeln!(out, "{json}").and_then(|()| out.flush());
        written.map_err(|error| failed(&error))
    }
}
