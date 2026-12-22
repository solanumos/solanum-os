use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::commands::{Gone, TARGET};
use crate::disks::Device;
use crate::layout::MAPPER;

const MOUNTS: &str = "/proc/self/mountinfo";
const BLOCKS: &str = "/sys/class/block";
const DEVICES: &str = "/dev";
const MAPPED: &str = "/dev/mapper/";
const DEEPEST: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub number: String,
    pub mapped: String,
    pub on: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub id: String,
    pub parent: String,
    pub place: String,
    pub block: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holds {
    pub blocks: BTreeMap<String, Block>,
    pub mounts: Vec<Mount>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sits {
    Nowhere,
    Here,
    Elsewhere,
}

fn unescaped(place: &str) -> String {
    let codes = [("\\040", " "), ("\\011", "\t"), ("\\012", "\n")];
    let plain = |text: String, (code, letter): (&str, &str)| text.replace(code, letter);
    codes
        .into_iter()
        .fold(place.to_string(), plain)
        .replace("\\134", "\\")
}

pub fn mount_points(mountinfo: &str) -> Vec<String> {
    let place = |line: &str| Some(unescaped(line.split(' ').nth(4)?));
    mountinfo.lines().filter_map(place).collect()
}

fn under(place: &str, folder: &str) -> bool {
    let rest = place.strip_prefix(folder);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn text(folder: &Path, name: &str) -> String {
    let text = fs::read_to_string(folder.join(name)).unwrap_or_default();
    text.trim().to_string()
}

fn name(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_str()?.to_string())
}

fn block(folder: &Path) -> Option<(String, Block)> {
    let place = fs::canonicalize(folder).ok()?;
    let slaves = fs::read_dir(place.join("slaves"));
    let slaves = slaves.into_iter().flatten().flatten();
    let mut on: Vec<String> = slaves.filter_map(|entry| name(&entry.path())).collect();
    if place.join("partition").exists() {
        on.extend(name(place.parent()?));
    }
    let found = Block {
        number: text(&place, "dev"),
        mapped: text(&place, "dm/name"),
        on,
    };
    Some((name(&place)?, found))
}

impl Holds {
    pub fn read() -> Holds {
        let entries = fs::read_dir(BLOCKS).into_iter().flatten().flatten();
        let blocks = entries.filter_map(|entry| block(&entry.path())).collect();
        let mountinfo = fs::read_to_string(MOUNTS).unwrap_or_default();
        let leads = |source: &str| name(&fs::canonicalize(source).ok()?);
        Holds::parse(blocks, &mountinfo, leads)
    }

    pub fn parse(
        blocks: BTreeMap<String, Block>,
        mountinfo: &str,
        leads: impl Fn(&str) -> Option<String>,
    ) -> Holds {
        let mut found = Holds {
            blocks,
            mounts: Vec::new(),
        };
        let mounts = mountinfo.lines().filter_map(|line| {
            let (mount, system) = line.split_once(" - ")?;
            let fields: Vec<&str> = mount.split(' ').collect();
            let source = unescaped(system.split(' ').nth(1)?);
            let number = *fields.get(2)?;
            let numbered = found
                .blocks
                .iter()
                .find(|(_, block)| !block.number.is_empty() && block.number == number);
            let named = || {
                let path = source.starts_with(DEVICES).then_some(source.as_str())?;
                leads(path).filter(|name| found.blocks.contains_key(name))
            };
            Some(Mount {
                id: fields.first()?.to_string(),
                parent: fields.get(1)?.to_string(),
                place: unescaped(fields.get(4)?),
                block: numbered.map(|(name, _)| name.clone()).or_else(named),
            })
        });
        found.mounts = mounts.collect();
        found
    }

    pub fn of(devices: &[Device]) -> Holds {
        let mut found = Holds::default();
        for device in devices {
            found.add(device, None);
        }
        found
            .mounts
            .sort_by(|one, other| one.place.cmp(&other.place));
        for at in 0..found.mounts.len() {
            let place = found.mounts[at].place.clone();
            let above = found.mounts[..at].iter().rev();
            let mut above = above.filter(|mount| mount.place != place);
            let parent = above.find(|mount| mount.place == "/" || under(&place, &mount.place));
            found.mounts[at].parent = parent.map(|mount| mount.id.clone()).unwrap_or_default();
        }
        found
    }

    fn add(&mut self, device: &Device, on: Option<&str>) {
        let mapped = device.path.strip_prefix(MAPPED).unwrap_or_default();
        let known = self.blocks.contains_key(&device.kname);
        let block = self.blocks.entry(device.kname.clone()).or_default();
        block.mapped = mapped.to_string();
        block.on.extend(on.map(str::to_string));
        let places = device.mounts.iter().filter(|place| place.starts_with('/'));
        for place in places.filter(|_| !known) {
            self.mounts.push(Mount {
                id: self.mounts.len().to_string(),
                parent: String::new(),
                place: place.clone(),
                block: Some(device.kname.clone()),
            });
        }
        for child in &device.children {
            self.add(child, Some(&device.kname));
        }
    }

    fn reaches(&self, block: &str, disk: &str, depth: usize) -> bool {
        let below = |on: &String| depth < DEEPEST && self.reaches(on, disk, depth + 1);
        let found = self.blocks.get(block);
        block == disk || found.is_some_and(|found| found.on.iter().any(below))
    }

    pub fn on(&self, block: &str, disk: &str) -> bool {
        self.reaches(block, disk, 0)
    }

    fn above(&self, mount: &Mount) -> Vec<&Mount> {
        let mut found = Vec::new();
        let mut parent = mount.parent.as_str();
        while let Some(next) = self.mounts.iter().find(|each| each.id == parent) {
            if next.id == mount.id || found.len() > self.mounts.len() {
                break;
            }
            found.push(next);
            parent = &next.parent;
        }
        found
    }

    fn within(&self, mount: &Mount, disk: &str) -> bool {
        let on = |mount: &Mount| mount.block.as_ref().is_some_and(|name| self.on(name, disk));
        self.above(mount).into_iter().any(on)
    }

    fn mount_on(&self, mount: &Mount, disk: &str) -> bool {
        match &mount.block {
            Some(block) => self.on(block, disk),
            None => self.within(mount, disk),
        }
    }

    pub fn places(&self, disk: &str) -> Vec<String> {
        let mine = self.mounts.iter().rev();
        let mut mine: Vec<&Mount> = mine.filter(|mount| self.mount_on(mount, disk)).collect();
        mine.sort_by_key(|mount| std::cmp::Reverse(self.above(mount).len()));
        mine.into_iter().map(|mount| mount.place.clone()).collect()
    }

    pub fn beside(&self, disk: &str) -> Option<&str> {
        let other = |mount: &&Mount| !self.mount_on(mount, disk) && self.within(mount, disk);
        self.mounts
            .iter()
            .find(other)
            .map(|mount| mount.place.as_str())
    }

    pub fn left(&self, disk: &str) -> Option<String> {
        let open =
            |(name, block): &(&String, &Block)| block.mapped == MAPPER && !self.on(name, disk);
        if self.blocks.iter().any(|found| open(&found)) {
            return Some(format!("{MAPPED}{MAPPER}"));
        }
        let mut mounts = self.mounts.iter();
        let left = |mount: &&Mount| under(&mount.place, TARGET) && !self.mount_on(mount, disk);
        mounts.find(left).map(|mount| mount.place.clone())
    }

    fn named(&self, path: &str) -> Option<&str> {
        let mut blocks = self.blocks.iter();
        let found = match path.strip_prefix(MAPPED) {
            Some(mapped) => blocks.find(|(_, block)| block.mapped == mapped)?,
            None => {
                let name = path.strip_prefix("/dev/")?;
                blocks.find(|(found, _)| *found == name)?
            }
        };
        Some(found.0)
    }

    pub fn sits(&self, held: &Gone, disk: &str) -> Sits {
        let here = match held {
            Gone::Mount(place) => {
                let mut mounts = self.mounts.iter().rev();
                let top = mounts.find(|mount| mount.place == *place);
                top.map(|mount| self.mount_on(mount, disk))
            }
            Gone::Device(path) => self.named(path).map(|name| self.on(name, disk)),
        };
        match here {
            None => Sits::Nowhere,
            Some(true) => Sits::Here,
            Some(false) => Sits::Elsewhere,
        }
    }
}
