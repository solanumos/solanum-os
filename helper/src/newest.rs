use std::error::Error;

use os_core::grub::Grub;
use os_core::kernels::{self, Lack};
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
    let found = kernels::read(&places)?;
    let mut grub = Grub {
        places: &places,
        runs: &mut here,
    };
    grub.newest()?;
    keep::unmark(&marks)?;
    let newest = found.newest().unwrap_or_default();
    let words = match found.first.as_deref().filter(|first| *first != newest) {
        Some(first) if found.lack == Lack::Driver => t(
            "The computer starts %s from the next start, since NVIDIA's driver isn't built for the newest kernel, %s",
            &[&first, &newest],
        ),
        Some(first) => t(
            "The computer starts %s from the next start, since the newest kernel, %s, has no boot image made for it",
            &[&first, &newest],
        ),
        None => t(
            "The computer starts the newest kernel, %s, from the next start",
            &[&newest],
        ),
    };
    events::send(&Event::new(Kind::Text, &words));
    Ok(())
}
