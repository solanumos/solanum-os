use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use solanum_common::words::t;

use crate::drivers::{self, Card, Driver};
use crate::kernels;
use crate::live;
use crate::places::Places;

const ASKED: &str = "asked";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aside {
    Asked,
    Failed,
    Unbuilt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graphics {
    pub cards: Vec<Card>,
    pub version: Option<String>,
    pub runs: Option<Driver>,
    pub kernel: String,
    pub aside: Option<Aside>,
}

fn version(places: &Places) -> Option<String> {
    let entries = fs::read_dir(places.driver_source()).ok()?;
    let entries = entries.flatten().map(|entry| entry.path());
    let versions = entries
        .filter(|path| !path.is_symlink() && path.join("source").exists())
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()));
    versions.max_by(|one, other| kernels::order(one, other))
}

fn runs(places: &Places) -> Option<Driver> {
    let all = [Driver::Nvidia, Driver::Nouveau];
    let mut loaded = all
        .into_iter()
        .filter(|driver| places.module(driver.word()).exists());
    loaded.next()
}

fn aside(places: &Places, version: &str, kernel: &str) -> Option<Aside> {
    let text = |path: PathBuf| kernels::text(&path).unwrap_or_default();
    let pair = format!("{version} {kernel}");
    let failed = text(places.driver_notes().join("failed"));
    if !kernel.is_empty() && !kernels::driven(places, kernel) {
        return Some(Aside::Unbuilt);
    }
    if failed.lines().any(|line| line == pair) {
        return Some(Aside::Failed);
    }
    (text(places.driver_now().join("aside")).trim() == ASKED).then_some(Aside::Asked)
}

pub fn older(cards: &[Card]) -> Option<String> {
    let card = cards.iter().find(|card| card.older())?;
    let words = "NVIDIA's own driver is for the GTX 16 series and newer, and %s is older";
    Some(t(words, &[&card.called()]))
}

impl Graphics {
    pub fn read(places: &Places) -> Graphics {
        Graphics::of(places, drivers::cards())
    }

    pub fn of(places: &Places, cards: Vec<Card>) -> Graphics {
        let version = version(places);
        let kernel = kernels::read(places).ok().and_then(|all| all.starting());
        let kernel = kernel.unwrap_or_default();
        Graphics {
            aside: version
                .as_deref()
                .and_then(|version| aside(places, version, &kernel)),
            runs: runs(places),
            cards,
            version,
            kernel,
        }
    }

    pub fn fits(&self) -> Result<(), String> {
        match drivers::driver(&self.cards) {
            Driver::InImage => Err(t("There's no NVIDIA card here", &[])),
            Driver::Nouveau => Err(older(&self.cards).unwrap_or_default()),
            Driver::Nvidia if live::secure_boot_on() => Err(t(
                "Secure Boot is on, and it keeps out every driver Debian didn't sign. Turn it off in the computer's own setup first",
                &[],
            )),
            Driver::Nvidia => Ok(()),
        }
    }

    pub fn next(&self) -> Driver {
        match (&self.version, self.aside) {
            _ if !self.cards.iter().any(Card::nvidia) => Driver::InImage,
            (Some(_), None | Some(Aside::Asked)) => Driver::Nvidia,
            _ => Driver::Nouveau,
        }
    }

    fn marks(&self, driver: Driver) -> String {
        match (self.runs == Some(driver), self.next() == driver) {
            (true, _) => t("in use", &[]),
            (false, true) => t("from the next start", &[]),
            (false, false) => String::new(),
        }
    }

    fn nvidia(&self) -> Value {
        let version = self.version.as_deref().unwrap_or_default();
        let given: [&dyn std::fmt::Display; 2] = [&version, &self.kernel];
        let detail = match (&self.version, self.aside) {
            (None, _) => t(
                "With its open kernel module, for games and CUDA. About 450 MB to download",
                &[],
            ),
            (_, None) => t("%s, with its open kernel module", &given[..1]),
            (_, Some(Aside::Failed)) => t(
                "%s. No desktop came up with it on Linux %s, so nouveau is used",
                &given,
            ),
            (_, Some(Aside::Unbuilt)) => t(
                "%s. It isn't built for Linux %s, so nouveau is used",
                &given,
            ),
            (_, Some(Aside::Asked)) => t(
                "%s. The kernel's options ask for nouveau at this start",
                &given[..1],
            ),
        };
        let offer = match (&self.version, self.aside) {
            (None, _) => "install",
            (_, Some(Aside::Failed | Aside::Unbuilt)) => "again",
            _ => "",
        };
        json!({"name": Driver::Nvidia.word(), "label": t("NVIDIA's own driver", &[]),
            "detail": detail, "marks": self.marks(Driver::Nvidia), "offer": offer})
    }

    fn nouveau(&self) -> Value {
        let own = t("It comes with the kernel, and is slower in games", &[]);
        let offer = if self.version.is_some() { "back" } else { "" };
        json!({"name": Driver::Nouveau.word(), "label": t("nouveau, the free driver", &[]),
            "detail": older(&self.cards).unwrap_or(own),
            "marks": self.marks(Driver::Nouveau), "offer": offer})
    }

    pub fn json(&self) -> Value {
        let offered = drivers::driver(&self.cards) == Driver::Nvidia || self.version.is_some();
        let drivers = match self.cards.iter().any(Card::nvidia) {
            false => Vec::new(),
            true if offered => vec![self.nvidia(), self.nouveau()],
            true => vec![self.nouveau()],
        };
        let cards: Vec<String> = self.cards.iter().map(Card::called).collect();
        json!({"cards": cards, "version": self.version, "kernel": self.kernel,
            "runs": self.runs.map(Driver::word), "next": self.next().word(), "drivers": drivers})
    }
}

pub fn built(places: &Places) -> Vec<String> {
    let all = kernels::releases(&places.boot()).into_iter();
    all.filter(|release| kernels::driven(places, release))
        .collect()
}
