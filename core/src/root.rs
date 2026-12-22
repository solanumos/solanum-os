use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use solanum_common::words::t;

use crate::bootimage;
use crate::kernels;
use crate::places::Places;

const LUKS2: &str = "CRYPT-LUKS2-";
const LUKS1: &str = "CRYPT-LUKS1-";
const CRYPT: &str = "CRYPT-";
const DEEPEST: usize = 8;
pub const BY_UUID: [&str; 2] = ["UUID=", "/dev/disk/by-uuid/"];
const NAMED: [(&str, &str); 6] = [
    ("UUID=", "disk/by-uuid"),
    ("PARTUUID=", "disk/by-partuuid"),
    ("LABEL=", "disk/by-label"),
    ("PARTLABEL=", "disk/by-partlabel"),
    ("ID=", "disk/by-id"),
    ("/dev/", ""),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Root {
    pub mapper: String,
    pub device: String,
    pub uuid: String,
    pub filesystem: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Absent {
    Plain,
    Several,
    Old(String),
    Unknown(String),
}

fn text(path: PathBuf) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    Some(text.trim().to_string()).filter(|text| !text.is_empty())
}

fn names(folder: PathBuf) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

fn mounted(mounts: &str, place: &str) -> Option<(String, String)> {
    let there = |line: &str| {
        let (at, source) = line.split_once(" - ")?;
        (at.split(' ').nth(4) == Some(place)).then_some(())?;
        let mut fields = source.split(' ');
        Some((fields.next()?.to_string(), fields.next()?.to_string()))
    };
    mounts.lines().filter_map(there).last()
}

fn block(places: &Places, source: &str) -> Option<String> {
    let path = fs::canonicalize(places.device(source)?).ok()?;
    Some(path.file_name()?.to_str()?.to_string())
}

fn together(places: &Places, block: &str) -> Vec<String> {
    let pools = names(places.btrfs());
    let devices = |pool: &String| names(places.btrfs().join(pool).join("devices"));
    let pool = pools
        .iter()
        .map(devices)
        .find(|names| names.iter().any(|name| name == block));
    pool.unwrap_or_else(|| vec![block.to_string()])
}

fn layers(places: &Places, block: &str, deep: usize) -> Vec<String> {
    let mut found = vec![block.to_string()];
    if deep > 0 {
        let under = names(places.blocks().join(block).join("slaves"));
        found.extend(under.iter().flat_map(|name| layers(places, name, deep - 1)));
    }
    found
}

pub fn modules(places: &Places) -> BTreeSet<String> {
    let mounts = fs::read_to_string(places.mounts()).unwrap_or_default();
    let mut found = BTreeSet::new();
    for (filesystem, source) in ["/", "/boot"]
        .iter()
        .filter_map(|place| mounted(&mounts, place))
    {
        found.insert(filesystem);
        let blocks = block(places, &source).map(|block| together(places, &block));
        for block in blocks.iter().flatten() {
            for layer in layers(places, block, DEEPEST) {
                let layer = places.blocks().join(layer);
                found.extend(bootimage::drivers(&layer));
                let level = text(layer.join("md/level"));
                found.extend(level.map(|level| format!("md-{level}")));
            }
        }
    }
    found
}

fn dashed(hex: &str) -> Option<String> {
    let whole = hex.len() == 32 && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    whole.then(|| {
        let parts = [
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..],
        ];
        parts.join("-")
    })
}

fn locked(places: &Places, block: &str) -> Result<(String, String, String), Absent> {
    let mut block = block.to_string();
    for _ in 0..DEEPEST {
        let folder = places.blocks().join(&block);
        let below = names(folder.join("slaves"));
        let uuid = text(folder.join("dm/uuid")).unwrap_or_default();
        if !folder.is_dir() {
            return Err(Absent::Unknown(folder.display().to_string()));
        }
        if below.is_empty() {
            return Err(Absent::Plain);
        }
        if below.len() > 1 {
            return Err(Absent::Several);
        }
        if !uuid.starts_with(CRYPT) {
            block.clone_from(&below[0]);
            continue;
        }
        let device = format!("/dev/{}", below[0]);
        if uuid.starts_with(LUKS1) {
            return Err(Absent::Old(device));
        }
        let hex = uuid.strip_prefix(LUKS2).and_then(|rest| rest.get(..32));
        let found = hex.and_then(dashed).zip(text(folder.join("dm/name")));
        return found
            .map(|(uuid, mapper)| (mapper, device, uuid))
            .ok_or(Absent::Unknown(uuid));
    }
    Err(Absent::Unknown(block))
}

pub fn find(places: &Places) -> Result<Root, Absent> {
    let mounts = fs::read_to_string(places.mounts())
        .map_err(|error| Absent::Unknown(format!("{}: {error}", places.mounts().display())))?;
    let Some((filesystem, source)) = mounted(&mounts, "/") else {
        let folder = "/ is a folder here, not a mount of its own. To repair a system from another, mount the system itself, as in mount -o subvol=@ DISK FOLDER, and chroot to that folder";
        return Err(Absent::Unknown(t(folder, &[])));
    };
    let Some(block) = block(places, &source) else {
        return Err(Absent::Unknown(source));
    };
    if together(places, &block).len() > 1 {
        return Err(Absent::Several);
    }
    let (mapper, device, uuid) = locked(places, &block)?;
    Ok(Root {
        mapper,
        device,
        uuid,
        filesystem,
    })
}

pub fn opens_a_disk(places: &Places) -> bool {
    let crypttab = kernels::text(&places.crypttab()).unwrap_or_default();
    let mut lines = crypttab.lines().map(str::trim);
    lines.any(|line| !line.is_empty() && !line.starts_with('#'))
}

pub fn elsewhere(places: &Places) -> bool {
    let apart = |mounts: String| {
        mounted(&mounts, "/").is_none_or(|(_, source)| !source.starts_with("/dev/"))
    };
    !opens_a_disk(places) && fs::read_to_string(places.mounts()).is_ok_and(apart)
}

fn crypts(places: &Places) -> BTreeSet<(PathBuf, String)> {
    let mounts = fs::read_to_string(places.mounts()).unwrap_or_default();
    let blocks = mounted(&mounts, "/")
        .and_then(|(_, source)| block(places, &source))
        .map(|block| together(places, &block))
        .unwrap_or_default();
    let all = blocks
        .iter()
        .flat_map(|block| layers(places, block, DEEPEST));
    let crypt = |layer: String| {
        let folder = places.blocks().join(layer);
        let uuid = text(folder.join("dm/uuid")).filter(|uuid| uuid.starts_with(CRYPT))?;
        Some((folder, uuid))
    };
    all.filter_map(crypt).collect()
}

pub fn encrypted(places: &Places) -> bool {
    !crypts(places).is_empty()
}

pub fn locks(places: &Places) -> Vec<(String, String)> {
    let lock = |(folder, uuid): &(PathBuf, String)| {
        let rest = [LUKS1, LUKS2]
            .iter()
            .find_map(|kind| uuid.strip_prefix(kind))?;
        let mapper = text(folder.join("dm/name")).unwrap_or_default();
        Some((mapper, dashed(rest.get(..32)?)?))
    };
    crypts(places).iter().filter_map(lock).collect()
}

fn same(places: &Places, source: &str, root: &Root) -> bool {
    let source = source.replace('"', "");
    if let Some(uuid) = BY_UUID.iter().find_map(|start| source.strip_prefix(start)) {
        return uuid.eq_ignore_ascii_case(&root.uuid);
    }
    let place = NAMED.iter().find_map(|(start, folder)| {
        let name = source.strip_prefix(start)?;
        Some(places.devices().join(folder).join(name))
    });
    let real = |path: &Path| fs::canonicalize(path).ok();
    let device = places.device(&root.device).and_then(|device| real(&device));
    device.is_some() && place.and_then(|place| real(&place)) == device
}

pub fn crypttab(places: &Places) -> Result<String, String> {
    let place = places.crypttab();
    let text = fs::read(&place).map(|data| String::from_utf8_lossy(&data).into_owned());
    text.map_err(|error| t("Can't read %s: %s", &[&place.display(), &error]))
}

pub fn line<'a>(crypttab: &'a str, mapper: &str) -> Option<Vec<&'a str>> {
    let mut lines = crypttab.lines().map(str::split_whitespace);
    lines.find_map(|fields| {
        let fields: Vec<&str> = fields.collect();
        (fields.len() > 1 && fields[0] == mapper).then_some(fields)
    })
}

pub fn by_uuid(fields: &[&str], uuid: &str) -> bool {
    let named = BY_UUID
        .iter()
        .find_map(|start| fields[1].strip_prefix(start));
    named.or_else(|| fields[0].strip_prefix("luks-")) == Some(uuid)
}

fn line_of<'a>(places: &Places, crypttab: &'a str, root: &Root) -> Option<Vec<&'a str>> {
    let mut lines = crypttab
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<&str>>());
    lines.find(|fields| {
        fields.len() > 1 && !fields[0].starts_with('#') && same(places, fields[1], root)
    })
}

pub fn listed(places: &Places, crypttab: &str, root: &Root) -> Result<Root, String> {
    let ours = line(crypttab, &root.mapper).or_else(|| line_of(places, crypttab, root));
    match ours {
        None => Err(t(
            "/etc/crypttab has no line for %s, the disk the system runs from",
            &[&root.mapper],
        )),
        Some(fields) if same(places, fields[1], root) => Ok(Root {
            mapper: fields[0].to_string(),
            ..root.clone()
        }),
        Some(fields) => Err(t(
            "/etc/crypttab says %s is %s, but the system runs from %s",
            &[&root.mapper, &fields[1], &root.device],
        )),
    }
}

impl Root {
    pub fn block(&self) -> &str {
        self.device.rsplit('/').next().unwrap_or(&self.device)
    }
}

impl fmt::Display for Absent {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let words = match self {
            Absent::Plain => t("The system isn't on an encrypted disk", &[]),
            Absent::Several => t(
                "The system is on more than one disk, and solanum-disk looks after one",
                &[],
            ),
            Absent::Old(device) => t(
                "%s is LUKS1, which solanum-disk doesn't look after",
                &[device],
            ),
            Absent::Unknown(what) => t("Can't tell which disk the system is on: %s", &[what]),
        };
        formatter.write_str(&words)
    }
}
