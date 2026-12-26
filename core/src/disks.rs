use std::fs::OpenOptions;
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use serde::{Deserialize, Deserializer};
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::groups::{self, Shared, Volumes};
use crate::holds::Holds;
use crate::live::{Live, PLACES};

pub const SMALLEST: u64 = 40 << 30;
pub const UNFINISHED: &str = "solanum-unfinished";
pub const ROOT_NAME: &str = "solanum";
pub const LISTING: [&str; 5] = [
    "--json",
    "--bytes",
    "--tree",
    "--output",
    "KNAME,PATH,SIZE,TYPE,MODEL,TRAN,RM,HOTPLUG,RO,PTTYPE,PTUUID,FSTYPE,UUID,PARTTYPE,PARTLABEL,PARTUUID,MOUNTPOINTS,SERIAL,WWN",
];
const INSTALLED: [&str; 2] = [UNFINISHED, ROOT_NAME];
const SECONDS: u64 = 10;
const SWAP: &str = "[SWAP]";
const MAPPED: &str = "/dev/mapper/";
const ISO: &str = "iso9660";
const LUKS: &str = "crypto_LUKS";
const WINDOWS_RESERVED: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
const WINDOWS_DATA: [&str; 2] = ["ebd0a0a2-b9e5-4433-87c0-68b6b72699c7", "0x7"];
const VIRTUAL: [&str; 4] = ["zram", "loop", "ram", "nbd"];
const LET_GO: [&str; 3] = ["part", "crypt", "lvm"];
const EXTENDED: [&str; 3] = ["0x5", "0xf", "0x85"];
const LINUX: [&str; 12] = [
    "btrfs",
    LUKS,
    "ext2",
    "ext3",
    "ext4",
    "f2fs",
    "LVM2_member",
    "linux_raid_member",
    "swap",
    "xfs",
    "zfs_member",
    "bcache",
];
const WRITABLE: [&str; 9] = [
    "vfat", "exfat", "ntfs", "ntfs3", "ext2", "ext3", "ext4", "btrfs", "f2fs",
];

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Device {
    pub kname: String,
    pub path: String,
    pub size: u64,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(deserialize_with = "text")]
    pub model: String,
    #[serde(rename = "tran", deserialize_with = "text")]
    pub transport: String,
    #[serde(rename = "rm")]
    pub removable: bool,
    pub hotplug: bool,
    #[serde(rename = "ro")]
    pub read_only: bool,
    #[serde(rename = "pttype", deserialize_with = "text")]
    pub table: String,
    #[serde(rename = "ptuuid", deserialize_with = "text")]
    pub table_id: String,
    #[serde(rename = "fstype", deserialize_with = "text")]
    pub system: String,
    #[serde(rename = "uuid", deserialize_with = "text")]
    pub system_id: String,
    #[serde(rename = "parttype", deserialize_with = "text")]
    pub part_type: String,
    #[serde(rename = "partlabel", deserialize_with = "text")]
    pub part_name: String,
    #[serde(rename = "partuuid", deserialize_with = "text")]
    pub part_id: String,
    #[serde(rename = "mountpoints", deserialize_with = "places")]
    pub mounts: Vec<String>,
    #[serde(deserialize_with = "text")]
    pub serial: String,
    #[serde(deserialize_with = "text")]
    pub wwn: String,
    #[serde(default)]
    pub children: Vec<Device>,
}

#[derive(Deserialize)]
struct Listing {
    blockdevices: Vec<Device>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contents {
    Windows,
    Unfinished,
    Linux,
    Files,
    Partitions,
    Empty,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Stick,
    MayBeStick,
    System,
    ReadOnly,
    Small,
    Nameless,
    Twin(String),
    Shared(Shared),
    Held(String),
    Beside(String),
    Left(String),
    Busy(String),
    Changed,
    Unread(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lost {
    Unnamed,
    Gone,
    Moved(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stick {
    pub path: String,
    pub id: String,
    pub name: String,
    pub system: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disks {
    pub devices: Vec<Device>,
    pub live: Live,
    pub volumes: Volumes,
    pub holds: Holds,
}

fn text<'de, D: Deserializer<'de>>(value: D) -> Result<String, D::Error> {
    let text = Option::<String>::deserialize(value)?.unwrap_or_default();
    Ok(text.trim().to_string())
}

fn places<'de, D: Deserializer<'de>>(value: D) -> Result<Vec<String>, D::Error> {
    let all = Vec::<Option<String>>::deserialize(value)?;
    Ok(all.into_iter().flatten().collect())
}

fn under(place: &str, folder: &str) -> bool {
    place
        .strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

pub fn size(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    match bytes {
        0..1_000_000_000 => format!("{} MB", (bytes + MB / 2) / MB),
        1_000_000_000..1_000_000_000_000 => format!("{} GB", (bytes / MB + 500) / 1000),
        _ => {
            let tenths = (bytes / MB + 50_000) / 100_000;
            match tenths % 10 {
                0 => format!("{} TB", tenths / 10),
                rest => format!("{}.{rest} TB", tenths / 10),
            }
        }
    }
}

pub fn root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

pub fn free(path: &str) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.read(true).custom_flags(libc::O_EXCL);
    options.open(path).map(drop)
}

impl Device {
    pub fn all(&self) -> Vec<&Device> {
        let mut found = vec![self];
        found.extend(self.children.iter().flat_map(Device::all));
        found
    }

    pub fn deepest_first(&self) -> Vec<&Device> {
        let mut found: Vec<&Device> = self
            .children
            .iter()
            .flat_map(Device::deepest_first)
            .collect();
        found.push(self);
        found
    }

    fn any(&self, wanted: impl Fn(&Device) -> bool) -> bool {
        self.all().into_iter().any(wanted)
    }

    pub fn short(&self) -> &str {
        self.path.strip_prefix("/dev/").unwrap_or(&self.path)
    }

    pub fn mapped(&self) -> &str {
        self.path.strip_prefix(MAPPED).unwrap_or(&self.path)
    }

    pub fn title(&self) -> String {
        match self.model.as_str() {
            "" => t("Disk", &[]),
            model => model.to_string(),
        }
    }

    pub fn name(&self) -> String {
        format!("{} ({}, {})", self.title(), self.short(), size(self.size))
    }

    pub fn id(&self) -> String {
        let named = [self.wwn.as_str(), self.serial.as_str()];
        named
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn external(&self) -> bool {
        self.transport == "usb" || self.removable
    }

    fn loose(&self) -> bool {
        self.external() || self.hotplug || self.transport == "mmc" || self.live_image()
    }

    fn live_image(&self) -> bool {
        self.any(|each| each.system == ISO)
    }

    fn real(&self) -> bool {
        let name = self.kname.as_str();
        let boot = name.starts_with("mmcblk") && name.contains("boot");
        self.kind == "disk" && !boot && !VIRTUAL.iter().any(|start| name.starts_with(start))
    }

    pub fn swaps(&self) -> bool {
        self.mounts.iter().any(|place| place == SWAP)
    }

    pub fn partitions(&self) -> Vec<&Device> {
        self.children
            .iter()
            .filter(|each| each.kind == "part")
            .collect()
    }

    pub fn unfinished(&self, id: &str) -> bool {
        self.partitions().into_iter().any(|part| {
            part.part_id.eq_ignore_ascii_case(id) && part.part_name == UNFINISHED && !id.is_empty()
        })
    }

    pub fn installed(&self) -> Option<&Device> {
        self.partitions()
            .into_iter()
            .find(|part| part.system == LUKS && INSTALLED.contains(&part.part_name.as_str()))
    }

    pub fn extended(&self) -> bool {
        EXTENDED.contains(&self.part_type.as_str())
    }

    pub fn encrypted(&self) -> bool {
        self.any(|each| each.system == LUKS)
    }

    fn windows(&self) -> bool {
        self.any(|each| {
            let data = WINDOWS_DATA
                .iter()
                .any(|kind| each.part_type.eq_ignore_ascii_case(kind));
            each.part_type.eq_ignore_ascii_case(WINDOWS_RESERVED)
                || each.system == "BitLocker"
                || (each.system == "ntfs" && data)
        })
    }

    pub fn contents(&self) -> Contents {
        if self.windows() {
            Contents::Windows
        } else if self.any(|each| each.part_name == UNFINISHED) {
            Contents::Unfinished
        } else if self.any(|each| LINUX.contains(&each.system.as_str())) {
            Contents::Linux
        } else if self.any(|each| !each.system.is_empty()) {
            Contents::Files
        } else if !self.children.is_empty() {
            Contents::Partitions
        } else {
            Contents::Empty
        }
    }

    fn held(&self) -> Option<&Device> {
        let below = self.all().into_iter().skip(1);
        below
            .into_iter()
            .find(|each| !LET_GO.contains(&each.kind.as_str()))
    }

    pub fn idle(&self) -> bool {
        let below = self.all().into_iter().skip(1);
        self.all().iter().all(|each| each.mounts.is_empty())
            && below.into_iter().all(|each| each.kind == "part")
    }
}

impl Disks {
    pub fn parse(listing: &str, live: Live) -> Result<Disks, String> {
        let odd = |why: &dyn std::fmt::Display| t("The list of disks can't be read: %s", &[why]);
        let found: Listing = serde_json::from_str(listing).map_err(|error| odd(&error))?;
        let devices = found.blockdevices;
        if devices.iter().any(|device| device.kind == "part") {
            return Err(odd(&"lsblk gave the partitions apart from their disks"));
        }
        let every = devices.iter().flat_map(Device::all);
        if let Some(other) = every
            .into_iter()
            .find(|each| !each.path.starts_with("/dev/"))
        {
            return Err(odd(&format!("{} isn't in /dev", other.path)));
        }
        let holds = Holds::of(&devices);
        Ok(Disks {
            devices,
            live,
            volumes: Volumes::Unasked,
            holds,
        })
    }

    pub fn read() -> Result<Disks, String> {
        let _ = Limit::secs(SECONDS).capture("udevadm", &["settle", "--timeout=5"]);
        let output = Limit::secs(SECONDS)
            .english()
            .capture("lsblk", &LISTING)
            .map_err(|error| t("Can't start %s: %s", &[&"lsblk", &error]))?;
        if output.timed_out {
            return Err(t(
                "A disk took too long to answer. Unplug the ones you don't need, and look again",
                &[],
            ));
        }
        if !output.ok() {
            let errors = output.errors();
            return Err(t("%s failed: %s", &[&"lsblk", &errors.trim()]));
        }
        let mut found = Disks::parse(&output.text(), Live::read())?;
        found.holds = Holds::read();
        if root() && found.devices.iter().any(groups::holds_volumes) {
            found.volumes = Volumes::read();
        }
        Ok(found)
    }

    pub fn all(&self) -> Vec<&Device> {
        let mut found: Vec<&Device> = self.devices.iter().filter(|each| each.real()).collect();
        found.sort_by_key(|disk| disk.external());
        found
    }

    fn holds_medium(&self, device: &Device) -> bool {
        let live = self.live.device.as_deref();
        device.any(|each| {
            let named = Path::new("/dev").join(&each.kname);
            live == Some(each.path.as_str())
                || live.is_some_and(|live| Path::new(live) == named)
                || each.mounts.iter().any(|place| under(place, PLACES))
        })
    }

    fn medium_known(&self) -> bool {
        let solid = self.devices.iter().filter(|device| device.kind != "loop");
        solid.into_iter().any(|device| self.holds_medium(device))
    }

    fn twin(&self, disk: &Device) -> Option<&Device> {
        let others = self
            .all()
            .into_iter()
            .filter(|other| other.path != disk.path);
        others.into_iter().find(|other| other.id() == disk.id())
    }

    pub fn refusals(&self, disk: &Device) -> Vec<Refusal> {
        let mut found = Vec::new();
        if self.holds_medium(disk) {
            found.push(Refusal::Stick);
        } else if self.live.started && !self.medium_known() && disk.loose() {
            found.push(Refusal::MayBeStick);
        }
        if disk.any(|each| each.mounts.iter().any(|place| place == "/")) {
            found.push(Refusal::System);
        }
        if disk.read_only {
            found.push(Refusal::ReadOnly);
        }
        if disk.size < SMALLEST {
            found.push(Refusal::Small);
        }
        if disk.id().is_empty() {
            found.push(Refusal::Nameless);
        } else if let Some(twin) = self.twin(disk) {
            found.push(Refusal::Twin(twin.short().to_string()));
        }
        let held = || Some(Refusal::Held(disk.held()?.short().to_string()));
        found.extend(groups::refusal(self, disk).or_else(held));
        let beside = self.holds.beside(&disk.kname).map(str::to_string);
        found.extend(beside.map(Refusal::Beside));
        found.extend(self.holds.left(&disk.kname).map(Refusal::Left));
        found
    }

    pub fn find(&self, path: &str, id: &str) -> Result<&Device, Lost> {
        if id.is_empty() {
            return Err(Lost::Unnamed);
        }
        let disks = self.all();
        let there = disks
            .iter()
            .find(|disk| disk.path == path && disk.id() == id);
        if let Some(disk) = there {
            return Ok(disk);
        }
        match disks.iter().find(|disk| disk.id() == id) {
            Some(disk) => Err(Lost::Moved(disk.short().to_string())),
            None => Err(Lost::Gone),
        }
    }

    fn keeps_files(&self, disk: &Device, target: &str) -> bool {
        disk.external()
            && !disk.id().is_empty()
            && !disk.read_only
            && disk.path != target
            && !self.holds_medium(disk)
            && !disk.live_image()
            && !disk.any(|each| INSTALLED.contains(&each.part_name.as_str()))
            && !disk.any(|each| each.mounts.iter().any(|place| place == "/"))
    }

    pub fn sticks(&self, target: &str) -> Vec<Stick> {
        let mut found = Vec::new();
        if self.live.started && !self.medium_known() {
            return found;
        }
        for disk in self.all() {
            if !self.keeps_files(disk, target) {
                continue;
            }
            let places = std::iter::once(disk).chain(&disk.children);
            for each in places.filter(|each| WRITABLE.contains(&each.system.as_str())) {
                let name = match each.path == disk.path {
                    true => disk.name(),
                    false => format!("{} · {}", disk.name(), each.short()),
                };
                found.push(Stick {
                    path: each.path.clone(),
                    id: disk.id(),
                    name,
                    system: each.system.clone(),
                });
            }
        }
        found
    }
}

impl Contents {
    pub fn word(self) -> &'static str {
        match self {
            Contents::Windows => "windows",
            Contents::Unfinished => "unfinished",
            Contents::Linux => "linux",
            Contents::Files => "files",
            Contents::Partitions => "partitions",
            Contents::Empty => "empty",
        }
    }

    pub fn words(self) -> String {
        match self {
            Contents::Windows => t("Windows", &[]),
            Contents::Unfinished => t("An install of SolanumOS that stopped partway", &[]),
            Contents::Linux => t("Linux", &[]),
            Contents::Files => t("Has files", &[]),
            Contents::Partitions => t("Has partitions", &[]),
            Contents::Empty => t("Empty", &[]),
        }
    }
}

impl Refusal {
    pub fn word(&self) -> &'static str {
        match self {
            Refusal::Stick => "stick",
            Refusal::MayBeStick => "may-be-stick",
            Refusal::System => "system",
            Refusal::ReadOnly => "read-only",
            Refusal::Small => "small",
            Refusal::Nameless => "nameless",
            Refusal::Twin(_) => "twin",
            Refusal::Shared(_) => "shared",
            Refusal::Held(_) => "held",
            Refusal::Beside(_) => "beside",
            Refusal::Left(_) => "left",
            Refusal::Busy(_) => "busy",
            Refusal::Changed => "changed",
            Refusal::Unread(_) => "unread",
        }
    }

    pub fn words(&self) -> String {
        match self {
            Refusal::Stick => t("It's the stick this installer runs from", &[]),
            Refusal::MayBeStick => t(
                "It can be unplugged, and the installer can't tell which disk it runs from, so this may be its own stick",
                &[],
            ),
            Refusal::System => t("The running system is on it", &[]),
            Refusal::ReadOnly => t("It's read-only", &[]),
            Refusal::Small => t("It's under %s", &[&size(SMALLEST)]),
            Refusal::Nameless => t(
                "It has no WWN and no serial, so the installer can't be sure it's the disk you picked. In a virtual machine, give the disk a serial in its settings",
                &[],
            ),
            Refusal::Twin(other) => t(
                "It has the same WWN and serial as %s, so the installer can't tell the two apart",
                &[other],
            ),
            Refusal::Shared(shared) => shared.words(),
            Refusal::Held(holder) => t(
                "%s is using it, and the installer can't make that let go",
                &[holder],
            ),
            Refusal::Beside(place) => t(
                "Something from another disk is mounted inside it, at %s. Unmount that first",
                &[place],
            ),
            Refusal::Left(place) => t(
                "An install that stopped partway left %s open, and it isn't on this disk. Restart from the stick, and start again",
                &[place],
            ),
            Refusal::Busy(place) => t(
                "Something is using %s, and the installer can't see what",
                &[place],
            ),
            Refusal::Changed => t(
                "It changed while the installer was reading it. Look at the disks again",
                &[],
            ),
            Refusal::Unread(why) => t("It can't be read: %s", &[why]),
        }
    }
}

impl Lost {
    pub fn word(&self) -> &'static str {
        match self {
            Lost::Unnamed => "unnamed",
            Lost::Gone => "gone",
            Lost::Moved(_) => "moved",
        }
    }

    pub fn words(&self) -> String {
        match self {
            Lost::Unnamed => t(
                "The request doesn't give the disk's WWN or serial. Pick the disk again",
                &[],
            ),
            Lost::Gone => t(
                "The disk you picked isn't there any more. Look at the disks again",
                &[],
            ),
            Lost::Moved(now) => t("The disk you picked is %s now. Pick it again", &[now]),
        }
    }
}
