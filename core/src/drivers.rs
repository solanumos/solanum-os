use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use solanum_common::run::Limit;
use solanum_common::words::t;

use crate::live::DRIVERS;

const NVIDIA: u16 = 0x10de;
const MAKERS: [(u16, &str, &str); 3] = [
    (0x8086, "Intel", "Intel Corporation "),
    (NVIDIA, "NVIDIA", "NVIDIA Corporation "),
    (0x1002, "AMD", "Advanced Micro Devices, Inc. [AMD/ATI] "),
];
const GTX_16: u16 = 0x1e00;
const NAMELESS: &str = "Device";
const DISPLAYS: [&str; 3] = ["0300", "0302", "0380"];
const LINE: &str = r"^\S+ [^\[]*\[([0-9a-f]{4})\]: (.*)\[([0-9a-f]{4}):([0-9a-f]{4})\]";
const DEVICES: &str = "/sys/bus/pci/devices";
const SECONDS: u64 = 10;

const PACKAGES: &str = include_str!("../../pool/nvidia/packages");
const PINS: &str =
    include_str!("../../package/solanum-system/files/etc/apt/preferences.d/solanum-nvidia");
const MAKER: &str = "@nvidia.com>";
pub const MODULE: &str = "nvidia";
pub const SOURCES: &str = "/etc/apt/sources.list.d";
pub const SOURCE: &str = "nvidia.sources";
pub const OURS: &str = "/usr/share/solanum/system/nvidia.sources";
pub const MODPROBE: &str = "/etc/modprobe.d";
pub const POWER_FILE: &str = "solanum-nvidia-power.conf";
pub const POWER: &str = "options nvidia NVreg_DynamicPowerManagement=0x02\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    pub vendor: u16,
    pub device: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    InImage,
    Nouveau,
    Nvidia,
}

impl Card {
    fn of(class: &str, name: &str, vendor: &str, device: &str) -> Option<Card> {
        if !DISPLAYS.contains(&class) {
            return None;
        }
        Some(Card {
            name: name.trim().to_string(),
            vendor: u16::from_str_radix(vendor, 16).ok()?,
            device: u16::from_str_radix(device, 16).ok()?,
        })
    }

    pub fn called(&self) -> String {
        if self.name.is_empty() || self.name.split(' ').next_back() == Some(NAMELESS) {
            let numbers = format!("{:04x}:{:04x}", self.vendor, self.device);
            return t("Unknown card, %s", &[&numbers]);
        }
        let made = MAKERS.iter().find(|(vendor, ..)| *vendor == self.vendor);
        let found = made.and_then(|(_, maker, start)| {
            let chip = self.name.strip_prefix(start)?;
            let model = chip
                .strip_suffix(']')
                .and_then(|chip| chip.rsplit_once('['));
            Some((maker, model.map_or(chip, |(_, model)| model)))
        });
        match found {
            None => self.name.clone(),
            Some((maker, model)) if model.starts_with(maker) => model.to_string(),
            Some((maker, model)) => format!("{maker} {model}"),
        }
    }

    pub fn nvidia(&self) -> bool {
        self.vendor == NVIDIA
    }

    pub fn older(&self) -> bool {
        self.nvidia() && self.device < GTX_16
    }
}

impl Driver {
    pub fn packages(self) -> Vec<&'static str> {
        match self {
            Driver::Nvidia => PACKAGES.split_whitespace().collect(),
            Driver::InImage | Driver::Nouveau => Vec::new(),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Driver::Nvidia => "nvidia",
            Driver::Nouveau => "nouveau",
            Driver::InImage => "in-image",
        }
    }
}

fn shape() -> Option<&'static Regex> {
    static SHAPE: OnceLock<Option<Regex>> = OnceLock::new();
    SHAPE.get_or_init(|| Regex::new(LINE).ok()).as_ref()
}

pub fn listed(lspci: &str) -> Vec<Card> {
    let Some(shape) = shape() else {
        return Vec::new();
    };
    lspci
        .lines()
        .filter_map(|line| shape.captures(line))
        .filter_map(|found| Card::of(&found[1], &found[2], &found[3], &found[4]))
        .collect()
}

fn field(device: &Path, name: &str) -> String {
    let text = fs::read_to_string(device.join(name)).unwrap_or_default();
    text.trim().trim_start_matches("0x").to_string()
}

fn on_bus(device: &Path) -> Option<Card> {
    let class = field(device, "class");
    Card::of(
        class.get(..4)?,
        "",
        &field(device, "vendor"),
        &field(device, "device"),
    )
}

fn bus() -> Vec<Card> {
    let Ok(entries) = fs::read_dir(DEVICES) else {
        return Vec::new();
    };
    let mut devices: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    devices.sort();
    devices.iter().filter_map(|device| on_bus(device)).collect()
}

pub fn cards() -> Vec<Card> {
    match Limit::secs(SECONDS).english().capture("lspci", &["-nn"]) {
        Ok(output) if output.ok() => listed(&output.text()),
        _ => bus(),
    }
}

pub fn pinned() -> Vec<&'static str> {
    let mut names = false;
    let mut found = Vec::new();
    for word in PINS.split_whitespace() {
        if word.ends_with(':') {
            names = word == "Package:";
        } else if names && word != "*" {
            found.push(word);
        }
    }
    found
}

pub fn in_the_way(installed: &str) -> Vec<String> {
    let (pinned, wanted) = (pinned(), Driver::Nvidia.packages());
    let own = |name: &str| name.starts_with(MODULE) && wanted.contains(&name);
    let found = installed.lines().filter_map(|line| {
        let mut fields = line.split('\t');
        let (name, bare) = (fields.next()?, fields.next()?);
        let maker = fields.next()?.ends_with(MAKER);
        (maker && pinned.contains(&bare) || own(bare)).then(|| name.to_string())
    });
    found.collect()
}

pub fn version(built: &str) -> Option<String> {
    let mut words = built.split_whitespace();
    let ours = words.next() == Some(Driver::Nvidia.word());
    ours.then(|| words.next().unwrap_or_default().to_string())
}

pub fn on_stick() -> Option<String> {
    fs::read_to_string(DRIVERS).map_or_else(|_| Some(String::new()), |built| version(&built))
}

pub fn driver(cards: &[Card]) -> Driver {
    match cards.iter().any(Card::nvidia) {
        false => Driver::InImage,
        true if cards.iter().any(Card::older) => Driver::Nouveau,
        true => Driver::Nvidia,
    }
}

pub fn two_makers(cards: &[Card]) -> bool {
    cards
        .iter()
        .any(|card| cards.iter().any(|other| other.vendor != card.vendor))
}
