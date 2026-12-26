use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use solanum_common::words::t;

pub const PLACES: &str = "/run/initramfs";
pub const IMAGE: &str = "/run/initramfs/live/LiveOS/squashfs.img";
pub const SUM: &str = "/run/initramfs/live/LiveOS/squashfs.img.sha256";
pub const LAYER: &str = "/run/initramfs/live/solanum/installer.squashfs";
pub const POOL: &str = "/run/initramfs/live/pool";
pub const SIGNED: &str = "/run/initramfs/live/pool/dists/pool/InRelease";
pub const DRIVERS: &str = "/run/initramfs/live/pool/drivers";
const DEVICE: &str = "/run/initramfs/livedev";
const PLACE: &str = "/run/initramfs/live";
const MOUNTS: &str = "/proc/self/mountinfo";
const NUMBERS: &str = "/sys/dev/block";
const CMDLINE: &str = "/proc/cmdline";
const UEFI: &str = "/sys/firmware/efi";
const SECURE_BOOT: &str =
    "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";
const ATTRIBUTES: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub started: bool,
    pub device: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Gone,
    NotLive,
    Legacy,
    SecureBoot,
}

pub fn started(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .map(|word| word.trim_matches('"'))
        .any(|word| {
            word == "rd.live.image"
                || word.starts_with("rd.live.image=")
                || word.starts_with("root=live:")
        })
}

impl Live {
    pub fn read() -> Live {
        let device = fs::canonicalize(DEVICE).ok();
        Live {
            started: fs::read_to_string(CMDLINE).map_or(true, |text| started(&text)),
            device: device.map(|path| path.to_string_lossy().into_owned()),
        }
    }
}

pub fn secure_boot(variable: &[u8]) -> bool {
    variable.get(ATTRIBUTES) == Some(&1)
}

pub fn secure_boot_on() -> bool {
    fs::read(SECURE_BOOT).is_ok_and(|data| secure_boot(&data))
}

pub fn number(mountinfo: &str) -> Option<&str> {
    let mut mounts = mountinfo.lines().rev().map(|line| line.split(' '));
    let mut stick = mounts.find(|fields| fields.clone().nth(4) == Some(PLACE))?;
    stick.nth(2).filter(|number| !number.starts_with("0:"))
}

pub fn gone() -> bool {
    let mounts = fs::read_to_string(MOUNTS).unwrap_or_default();
    let unplugged = number(&mounts).is_some_and(|number| !Path::new(NUMBERS).join(number).exists());
    let unread = |error: std::io::Error| error.kind() != ErrorKind::PermissionDenied;
    unplugged || Path::new(IMAGE).is_file() && fs::read(SUM).is_err_and(unread)
}

pub fn blocks() -> Vec<Block> {
    let mut found = Vec::new();
    if gone() {
        found.push(Block::Gone);
    } else if !Path::new(IMAGE).is_file() {
        found.push(Block::NotLive);
    }
    if !Path::new(UEFI).is_dir() {
        found.push(Block::Legacy);
    } else if secure_boot_on() {
        found.push(Block::SecureBoot);
    }
    found
}

impl Block {
    pub fn word(self) -> &'static str {
        match self {
            Block::Gone => "gone",
            Block::NotLive => "not-live",
            Block::Legacy => "legacy",
            Block::SecureBoot => "secure-boot",
        }
    }

    pub fn words(self) -> String {
        match self {
            Block::Gone => t(
                "The installer's stick was pulled out or lost its contact. Plug it in again, best straight into the computer, restart from it, and leave it in",
                &[],
            ),
            Block::NotLive => t(
                "The installer runs only from the SolanumOS stick: %s isn't here",
                &[&IMAGE],
            ),
            Block::Legacy => t(
                "This computer started the stick in legacy BIOS mode, and SolanumOS needs UEFI. Restart, and pick the stick's UEFI entry in the boot menu",
                &[],
            ),
            Block::SecureBoot => t(
                "Secure Boot only starts systems that Microsoft has signed, and SolanumOS isn't one of them. Restart into the computer's own settings (often F2, F10 or Del) and turn it off. Windows may ask for its BitLocker recovery key after that: look for yours first, at aka.ms/myrecoverykey",
                &[],
            ),
        }
    }
}
