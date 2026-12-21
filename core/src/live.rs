use std::fs;

pub const PLACES: &str = "/run/initramfs";
pub const IMAGE: &str = "/run/initramfs/live/LiveOS/squashfs.img";
pub const LAYER: &str = "/run/initramfs/live/solanum/installer.squashfs";
pub const POOL: &str = "/run/initramfs/live/pool";
const DEVICE: &str = "/run/initramfs/livedev";
const CMDLINE: &str = "/proc/cmdline";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub started: bool,
    pub device: Option<String>,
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
