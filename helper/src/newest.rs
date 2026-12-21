use std::error::Error;

use os_core::grub::Grub;
use os_core::kernels;
use os_core::places::Places;
use os_core::runs::{Here, Runs};
use solanum_common::events::{self, Event, Kind};
use solanum_common::privilege::Call;
use solanum_common::words::t;

use crate::keep;

pub fn run(_call: &Call) -> Result<(), Box<dyn Error>> {
    let (places, mut here) = (Places::default(), Here::default());
    here.without_apt()?;
    let marks = keep::marked()?;
    let mut grub = Grub {
        places: &places,
        runs: &mut here,
    };
    grub.newest()?;
    keep::unmark(&marks)?;
    let releases = kernels::releases(&places.boot());
    let newest = releases.last().map(String::as_str).unwrap_or_default();
    let words = "The computer starts the newest kernel, %s, from the next start";
    events::send(&Event::new(Kind::Text, &t(words, &[&newest])));
    Ok(())
}
