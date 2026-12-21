use std::error::Error;
use std::fs;
use std::path::Path;

use os_core::kernels::{self, BOOT, KEPT, Start};
use solanum_common::events::{self, Event, Kind};
use solanum_common::lock;
use solanum_common::privilege::Call;
use solanum_common::words::t;

use crate::keep::{self, GRUB_TIME, UPDATE_GRUB};

type Done = Result<(), Box<dyn Error>>;

fn newest_starts() -> Done {
    let found = kernels::menu_default(&keep::menu());
    if found.is_some_and(|entry| kernels::start(&entry) == Start::Newest) {
        return Ok(());
    }
    let other = "GRUB still starts another kernel: GRUB_DEFAULT in /etc/default/grub or a file in /etc/default/grub.d chooses it";
    Err(t(other, &[]).into())
}

pub fn run(_call: &Call) -> Done {
    let _held = lock::changing("solanum-os")?;
    let before = keep::kept_now()?;
    let marks = keep::marked()?;
    if before.is_some() {
        fs::remove_file(KEPT)?;
    }
    if let Err(why) = keep::ran(UPDATE_GRUB, &[], GRUB_TIME).and_then(|()| newest_starts()) {
        if before.is_some() {
            return Err(keep::told(why, keep::put_back(before)));
        }
        return Err(why);
    }
    keep::unmark(&marks)?;
    let releases = kernels::releases(Path::new(BOOT));
    let newest = releases.last().map(String::as_str).unwrap_or_default();
    let words = "The computer starts the newest kernel, %s, from the next start";
    events::send(&Event::new(Kind::Text, &t(words, &[&newest])));
    Ok(())
}
