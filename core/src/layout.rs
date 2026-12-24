use std::fs;
use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;
use solanum_common::words::t;

pub const MAPPER: &str = "solanum_crypt";
const FRESH: &str = "/proc/sys/kernel/random/uuid";
const SHAPE: &str = "^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$";
const PARTITIONS: &str = "/dev/disk/by-partuuid";
const FAT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    pub name: &'static str,
    pub place: &'static str,
    pub options: &'static str,
}

const fn volume(name: &'static str, place: &'static str) -> Volume {
    Volume {
        name,
        place,
        options: "noatime,compress=zstd:1",
    }
}

pub const VOLUMES: [Volume; 7] = [
    volume("@", "/"),
    volume("@home", "/home"),
    volume("@snapshots", "/.snapshots"),
    volume("@var_log", "/var/log"),
    Volume {
        name: "@swap",
        place: "/swap",
        options: "noatime",
    },
    volume("@docker", "/var/lib/docker"),
    volume("@containers", "/var/lib/containers"),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ids {
    pub efi: String,
    pub boot: String,
    pub root: String,
    pub system: String,
}

fn fresh() -> Result<String, String> {
    let read = fs::read_to_string(FRESH);
    let id = read.map_err(|error| t("Can't read %s: %s", &[&FRESH, &error]))?;
    Ok(id.trim().to_string())
}

fn shaped(id: &str) -> bool {
    static FOUND: OnceLock<Option<Regex>> = OnceLock::new();
    let shape = FOUND.get_or_init(|| Regex::new(SHAPE).ok());
    shape.as_ref().is_some_and(|shape| shape.is_match(id))
}

pub fn partition(id: &str) -> String {
    format!("{PARTITIONS}/{id}")
}

impl Volume {
    pub fn mounting(&self) -> String {
        format!("subvol={},{}", self.name, self.options)
    }
}

impl Ids {
    pub fn new(efi: &str, boot: &str, root: &str, system: &str) -> Result<Ids, String> {
        let all = [efi, boot, root, system];
        let twice = |at: usize| all[..at].contains(&all[at]);
        let odd = |at: &usize| !shaped(all[*at]) || twice(*at);
        if let Some(at) = (0..all.len()).find(odd) {
            return Err(t(
                "%s can't name a partition: it isn't a GUID of its own",
                &[&all[at]],
            ));
        }
        Ok(Ids {
            efi: efi.to_string(),
            boot: boot.to_string(),
            root: root.to_string(),
            system: system.to_string(),
        })
    }

    pub fn fresh() -> Result<Ids, String> {
        Ids::new(&fresh()?, &fresh()?, &fresh()?, &fresh()?)
    }

    pub fn fat(&self) -> String {
        self.efi.chars().take(FAT).collect()
    }

    fn fat_shown(&self) -> String {
        let id = self.fat().to_ascii_uppercase();
        let (first, second) = id.split_at(FAT / 2);
        format!("{first}-{second}")
    }

    pub fn fstab(&self) -> String {
        let mut text = String::new();
        for volume in &VOLUMES {
            let (place, options) = (volume.place, volume.mounting());
            text.push_str(&format!(
                "UUID={} {place} btrfs {options} 0 0\n",
                self.system
            ));
        }
        text.push_str(&format!("UUID={} /boot ext4 defaults 0 2\n", self.boot));
        let efi = self.fat_shown();
        text.push_str(&format!(
            "UUID={efi} /boot/efi vfat umask=0077,nofail 0 1\n"
        ));
        text
    }

    pub fn crypttab(&self) -> String {
        format!("{MAPPER} UUID={} none luks,discard,tries=0\n", self.root)
    }
}
