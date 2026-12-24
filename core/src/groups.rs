use serde::Deserialize;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::disks::{Device, Disks, Refusal};

const SECONDS: u64 = 30;
const LISTING: [&str; 5] = [
    "--readonly",
    "--reportformat",
    "json",
    "--options",
    "pv_name,vg_name,vg_uuid",
];
pub const VOLUMES: &str = "LVM2_member";
const RAID: &str = "raid_member";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Volumes(String),
    Raid,
    Btrfs,
    Zfs,
    Device(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub kind: Kind,
    pub with: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Member {
    #[serde(rename = "pv_name")]
    pub path: String,
    #[serde(rename = "vg_name")]
    pub name: String,
    #[serde(rename = "vg_uuid")]
    pub group: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Volumes {
    #[default]
    Unasked,
    Known(Vec<Member>),
    Unread(String),
}

#[derive(Deserialize)]
struct Listed {
    report: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    pv: Vec<Member>,
}

impl Kind {
    fn of(system: &str) -> Option<Kind> {
        match system {
            "btrfs" => Some(Kind::Btrfs),
            "zfs_member" => Some(Kind::Zfs),
            system if system.ends_with(RAID) => Some(Kind::Raid),
            _ => None,
        }
    }

    fn across(device: &Device) -> Kind {
        match device.kind.as_str() {
            "lvm" => Kind::Volumes(group_of(device.mapped())),
            kind if kind.starts_with("raid") => Kind::Raid,
            _ => Kind::Device(device.mapped().to_string()),
        }
    }
}

fn group_of(volume: &str) -> String {
    let whole = volume.replace("--", "\0");
    let group = whole
        .split_once('-')
        .map_or(whole.as_str(), |found| found.0);
    group.replace('\0', "-")
}

impl Volumes {
    pub fn parse(report: &str) -> Volumes {
        match serde_json::from_str::<Listed>(report) {
            Ok(listed) => {
                Volumes::Known(listed.report.into_iter().flat_map(|page| page.pv).collect())
            }
            Err(error) => Volumes::Unread(error.to_string()),
        }
    }

    pub fn read() -> Volumes {
        let found = Limit::secs(SECONDS).english().capture("pvs", &LISTING);
        match found {
            Ok(output) if output.ok() => Volumes::parse(&output.text()),
            Ok(output) => Volumes::Unread(t("%s failed: %s", &[&"pvs", &output.errors().trim()])),
            Err(error) => Volumes::Unread(t("Can't start %s: %s", &[&"pvs", &error])),
        }
    }
}

impl Member {
    fn is(&self, device: &Device) -> bool {
        self.path == device.path || self.path.strip_prefix("/dev/") == Some(&device.kname)
    }
}

fn holders(disks: &Disks, disk: &Device, wanted: impl Fn(&Device) -> bool) -> Vec<String> {
    let others = disks.devices.iter().filter(|other| other.path != disk.path);
    others
        .filter(|other| other.all().into_iter().any(&wanted))
        .map(|other| other.short().to_string())
        .collect()
}

fn volumes(disks: &Disks, disk: &Device, members: &[Member]) -> Option<Shared> {
    let own = |member: &Member| disk.all().into_iter().any(|each| member.is(each));
    let mine = members
        .iter()
        .filter(|member| !member.group.is_empty() && own(member));
    for member in mine {
        let mut with = Vec::new();
        let same = members.iter().filter(|other| other.group == member.group);
        for other in same.filter(|other| !own(other)) {
            let mut found = holders(disks, disk, |each| other.is(each));
            if found.is_empty() {
                found.push(away());
            }
            with.extend(
                found
                    .into_iter()
                    .filter(|name| !with.contains(name))
                    .collect::<Vec<_>>(),
            );
        }
        if !with.is_empty() {
            let kind = Kind::Volumes(member.name.clone());
            return Some(Shared { kind, with });
        }
    }
    None
}

fn unlisted(disk: &Device, members: &[Member]) -> Option<Refusal> {
    let all = disk.all().into_iter();
    let mut held = all.filter(|each| each.system == VOLUMES);
    let missing = held.find(|each| !members.iter().any(|member| member.is(each)))?;
    let words = t("LVM doesn't say what %s belongs to", &[&missing.short()]);
    Some(Refusal::Unread(words))
}

pub fn holds_volumes(device: &Device) -> bool {
    device.all().into_iter().any(|each| each.system == VOLUMES)
}

pub fn refusal(disks: &Disks, disk: &Device) -> Option<Refusal> {
    for each in disk.all() {
        let below = each.path != disk.path;
        let across = holders(disks, disk, |other| below && other.path == each.path);
        if !across.is_empty() {
            let kind = Kind::across(each);
            return Some(Refusal::Shared(Shared { kind, with: across }));
        }
        let Some(kind) = Kind::of(&each.system) else {
            continue;
        };
        let twin =
            |other: &Device| other.system == each.system && other.system_id == each.system_id;
        let with = holders(disks, disk, twin);
        if !with.is_empty() {
            return Some(Refusal::Shared(Shared { kind, with }));
        }
    }
    if !holds_volumes(disk) {
        return None;
    }
    match &disks.volumes {
        Volumes::Unasked => None,
        Volumes::Unread(why) => Some(Refusal::Unread(why.clone())),
        Volumes::Known(members) => volumes(disks, disk, members)
            .map(Refusal::Shared)
            .or_else(|| unlisted(disk, members)),
    }
}

fn away() -> String {
    t("a disk that isn't here", &[])
}

impl Shared {
    pub fn words(&self) -> String {
        let with = self.with.join(", ");
        let words = match &self.kind {
            Kind::Volumes(name) => t(
                "It holds the volume group %s together with %s, and erasing it would take what's on both",
                &[name, &with],
            ),
            Kind::Raid => t(
                "It's in one RAID with %s, and erasing it would damage what's on both",
                &[&with],
            ),
            Kind::Btrfs => t(
                "It holds one btrfs filesystem together with %s, and erasing it would damage what's on both",
                &[&with],
            ),
            Kind::Zfs => t(
                "It holds one ZFS pool together with %s, and erasing it would damage what's on both",
                &[&with],
            ),
            Kind::Device(name) => t(
                "%s lies on it and on %s, and erasing it would damage what's on both",
                &[name, &with],
            ),
        };
        let next = "If that one is gone for good, erase this one in another system first";
        match self.with.contains(&away()) {
            true => format!("{words}. {}", t(next, &[])),
            false => words,
        }
    }
}
