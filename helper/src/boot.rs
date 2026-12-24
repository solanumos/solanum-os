use std::error::Error;

use os_core::look;
use os_core::paint::{Colours, Paint};
use os_core::places::Places;
use os_core::runs::Here;
use os_core::startup::Boot;
use solanum_common::privilege::Call;

use crate::disk::{self, Person};

type Changed = Result<(), Box<dyn Error>>;

fn with(change: impl FnOnce(&mut Boot) -> Result<(), String>) -> Changed {
    let (places, mut here, mut person) = (Places::default(), Here::default(), Person);
    let done = change(&mut Boot {
        places: &places,
        runs: &mut here,
        talks: &mut person,
    });
    let _ = look::look(&places, &mut here);
    Ok(done?)
}

pub fn menu(call: &Call) -> Changed {
    let shown = match call.args.first().map(String::as_str) {
        Some("shown") => Some(true),
        Some("hidden") => Some(false),
        _ => None,
    };
    let seconds = call.args.get(1).map(|text| text.parse()).transpose()?;
    with(|boot| boot.menu(shown, seconds))
}

pub fn splash(call: &Call) -> Changed {
    let on = call.args.first().is_some_and(|arg| arg == "on");
    with(|boot| boot.splash(on))
}

pub fn theme(call: &Call) -> Changed {
    let colours = match call.args.is_empty() {
        true => None,
        false => Some(Colours::read(&call.args)?),
    };
    let (places, mut here, mut person) = (Places::default(), Here::default(), Person);
    let release = disk::starting(&places)?;
    let mut paint = Paint {
        places: &places,
        runs: &mut here,
        talks: &mut person,
    };
    paint.change(colours, &release)?;
    Ok(())
}

pub fn add(call: &Call) -> Changed {
    with(|boot| boot.add(&call.args))
}

pub fn remove(call: &Call) -> Changed {
    with(|boot| boot.remove(&call.args))
}
