use serde::{Deserialize, Serialize};
use solanum_common::words::t;

use crate::commands::{self, TARGET};
use crate::desk::Desk;
use crate::disks::{Device, Disks};
use crate::hands::{Hands, ran};
use crate::layout::MAPPER;
use crate::luks;
use crate::recovery;

pub const FOLDER: &str = "/var/lib/solanum/os";
pub const MARK: &str = "recovery-key-unconfirmed";

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Confirm {
    pub disk: String,
    pub disk_id: String,
    pub key: String,
}

impl Confirm {
    pub fn of(desk: &Desk) -> Confirm {
        let wishes = desk.wishes();
        Confirm {
            disk: wishes.disk.clone(),
            disk_id: wishes.disk_id.clone(),
            key: desk.progress.key().unwrap_or_default().to_string(),
        }
    }
}

fn unmarked(hands: &mut dyn Hands) -> Result<(), String> {
    for command in commands::mount_again() {
        ran(hands, &command, None)?;
    }
    let gone = hands.remove(&format!("{TARGET}{FOLDER}"), MARK);
    let unmounted = ran(hands, &commands::unmount_system(), None);
    gone.and(unmounted)
}

fn opened(hands: &mut dyn Hands, root: &Device, key: Vec<u8>) -> Result<(), String> {
    if hands.mounted(TARGET) || hands.there(&format!("/dev/mapper/{MAPPER}")) {
        return Err(t("The new system is still open", &[]));
    }
    ran(hands, &commands::open_again(&root.path), Some(key))
}

pub fn confirmed(hands: &mut dyn Hands, disks: &Disks, asked: &Confirm) -> Result<(), String> {
    if !recovery::valid(&asked.key) {
        return Err(t("That isn't a recovery key", &[]));
    }
    let disk = disks.find(&asked.disk, &asked.disk_id);
    let disk = disk.map_err(|lost| lost.words())?;
    let none = || t("There's no new system on %s", &[&disk.name()]);
    let root = disk.installed().ok_or_else(none)?;
    opened(hands, root, luks::one_line(&asked.key)?)?;
    let gone = unmarked(hands);
    let closed = ran(hands, &commands::close_disk(), None);
    gone.and(closed)
}
