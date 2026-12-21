use std::error::Error;
use std::fs;

use os_core::disk::{Disk, Done, Stop};
use os_core::kernels;
use os_core::places::Places;
use os_core::root::{self, Root};
use os_core::runs::{Here, Talks};
use os_core::{look, unlock};
use solanum_common::events::{self, Answer, Ending, Event, Kind};
use solanum_common::log;
use solanum_common::privilege::Call;
use solanum_common::words::t;

type Changed = Result<(), Box<dyn Error>>;

pub struct Person;

fn ask(kind: Kind, question: &str) -> Option<String> {
    match events::ask(&Event::new(kind, question)) {
        Answer::Given(text) => Some(text),
        Answer::Stopped => None,
    }
}

impl Talks for Person {
    fn secret(&mut self, question: &str) -> Option<String> {
        ask(Kind::Password, question)
    }

    fn typed(&mut self, question: &str) -> Option<String> {
        ask(Kind::Input, question)
    }

    fn say(&mut self, kind: Kind, text: &str) {
        events::send(&Event::new(kind, text));
    }
}

pub fn starting(places: &Places) -> Result<String, String> {
    kernels::read(places)?
        .starting()
        .ok_or_else(|| t("There's no kernel in /boot", &[]))
}

fn found(places: &Places) -> Result<Root, String> {
    let root = root::find(places).map_err(|absent| absent.to_string())?;
    let crypttab = places.crypttab();
    let text = fs::read_to_string(&crypttab)
        .map_err(|error| t("Can't read %s: %s", &[&crypttab.display(), &error]))?;
    root::listed(places, &text, &root)?;
    Ok(root)
}

fn with(change: impl FnOnce(&mut Disk) -> Done<()>) -> Changed {
    let places = Places::default();
    let found = found(&places)?;
    let (mut here, mut person) = (Here::default(), Person);
    let done = change(&mut Disk {
        places: places.clone(),
        root: found,
        runs: &mut here,
        talks: &mut person,
    });
    if let Err(why) = look::look(&places, &mut here) {
        log::warn(format_args!("what the disk holds isn't noted: {why}"));
    }
    match done {
        Ok(()) => Ok(()),
        Err(Stop::Failed(why)) => Err(why.into()),
        Err(Stop::Left) => {
            person.say(Kind::Skip, &t("Nothing changed", &[]));
            Err(Box::new(Ending {
                code: Some(1),
                ..Ending::default()
            }))
        }
    }
}

pub fn password(_call: &Call) -> Changed {
    with(|disk| disk.password())
}

pub fn make_key(_call: &Call) -> Changed {
    with(|disk| disk.make_key())
}

pub fn remove_key(_call: &Call) -> Changed {
    with(|disk| disk.remove_key())
}

pub fn check_key(_call: &Call) -> Changed {
    with(|disk| disk.check_key())
}

pub fn tpm_on(_call: &Call) -> Changed {
    let places = Places::default();
    if let Some(why) = unlock::missing(&places) {
        return Err(why.into());
    }
    let release = starting(&places)?;
    let package = kernels::package(&places, &release)?;
    kernels::startable(&places, &release, package.as_deref())?;
    with(|disk| disk.tpm_on(&release))
}

pub fn tpm_off(_call: &Call) -> Changed {
    let release = starting(&Places::default()).unwrap_or_default();
    with(|disk| disk.tpm_off(&release))
}

pub fn image(_call: &Call) -> Changed {
    let release = starting(&Places::default())?;
    with(|disk| disk.rebuilt(&release))
}

pub fn look(_call: &Call) -> Changed {
    look::look(&Places::default(), &mut Here::default())?;
    Ok(())
}
