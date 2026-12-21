use std::error::Error;

use os_core::grub::Grub;
use os_core::places::Places;
use os_core::runs::{Here, Runs};
use solanum_common::events::{self, Event, Kind};
use solanum_common::privilege::Call;
use solanum_common::words::t;

use crate::keep;

pub fn run(call: &Call) -> Result<(), Box<dyn Error>> {
    let (places, mut here) = (Places::default(), Here::default());
    here.without_apt()?;
    let release = call.args.first().map(String::as_str).unwrap_or_default();
    keep::chosen(&places, release)?;
    let mut grub = Grub {
        places: &places,
        runs: &mut here,
    };
    grub.once(release)?;
    let words = "The computer starts %s at the next start, once";
    events::send(&Event::new(Kind::Text, &t(words, &[&release])));
    Ok(())
}
