use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use solanum_common::words::t;

use crate::bootimage::{self, Problem};
use crate::images;
use crate::kernels;
use crate::keymap;
use crate::luks::{self, Header};
use crate::places::Places;
use crate::root::{self, Absent, Root};
use crate::runs::Runs;
use crate::startup;
use crate::unlock;

const KEYS: &str = "disk.json";
const IMAGES: &str = "boot-images.json";
const MOST: u64 = 1 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    pub uuid: String,
    pub passwords: usize,
    pub recovery: usize,
    pub tpm: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub size: u64,
    pub changed: i64,
    pub lacks: String,
    pub pin: bool,
    #[serde(default)]
    pub keyboard: String,
    #[serde(default)]
    pub console: Option<String>,
}

struct Judged {
    lacks: String,
    console: String,
    pin: bool,
}

pub type Images = BTreeMap<String, Seen>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fit {
    Starts { pin: bool },
    Splash(String),
    Lacks(String),
    Older,
    Unseen,
    Missing,
}

fn noted<T: DeserializeOwned>(places: &Places, name: &str) -> Option<T> {
    let text = solanum_common::fs::read_text(&places.seen().join(name), MOST).ok()?;
    serde_json::from_str(&text).ok()
}

fn note<T: Serialize>(places: &Places, name: &str, seen: &T) -> Result<(), String> {
    let place = places.seen().join(name);
    let failed = |error: io::Error| t("Can't write %s: %s", &[&place.display(), &error]);
    let text = serde_json::to_string(seen).map_err(|error| failed(error.into()))?;
    fs::create_dir_all(places.seen()).map_err(failed)?;
    solanum_common::fs::install(&place, format!("{text}\n").as_bytes(), 0o644).map_err(failed)
}

fn forget(places: &Places, name: &str) {
    let _ = fs::remove_file(places.seen().join(name));
}

pub fn keys(places: &Places, root: &Root) -> Option<Keys> {
    noted::<Keys>(places, KEYS).filter(|keys| keys.uuid == root.uuid)
}

fn stamp(image: &Path) -> Option<(u64, i64)> {
    let info = fs::metadata(image).ok().filter(fs::Metadata::is_file)?;
    Some((info.size(), info.mtime()))
}

fn keyboard(places: &Places) -> String {
    keymap::settings(places).unwrap_or_else(|why| why)
}

pub fn fit(places: &Places, release: &str) -> Fit {
    let Some((size, changed)) = stamp(&bootimage::path(&places.boot(), release)) else {
        return Fit::Missing;
    };
    let images: Images = noted(places, IMAGES).unwrap_or_default();
    let seen = images
        .get(release)
        .filter(|seen| (seen.size, seen.changed) == (size, changed));
    let Some(seen) = seen else {
        return Fit::Unseen;
    };
    if seen.keyboard != keyboard(places) {
        return Fit::Older;
    }
    let splash = images::splash_types(places);
    let lacks = match splash {
        true => Some(&seen.lacks),
        false => seen.console.as_ref(),
    };
    match lacks {
        None => Fit::Unseen,
        Some(lacks) if lacks.is_empty() => Fit::Starts { pin: seen.pin },
        Some(lacks) if !splash && seen.lacks.is_empty() && startup::could_splash(places) => {
            Fit::Splash(lacks.clone())
        }
        Some(lacks) => Fit::Lacks(lacks.clone()),
    }
}

pub fn kept(places: &Places, release: &str, why: &str) -> Result<(), String> {
    let image = stamp(&bootimage::path(&places.boot(), release));
    let Some((size, changed)) = image.filter(|_| root::find(places).is_ok()) else {
        return Ok(());
    };
    let words =
        "The kernel %s was installed again, and its boot image is still the one from before: %s";
    let words = t(words, &[&release, &why]);
    let seen = Seen {
        size,
        changed,
        lacks: words.clone(),
        pin: false,
        keyboard: keyboard(places),
        console: Some(words),
    };
    let mut images: Images = noted(places, IMAGES).unwrap_or_default();
    images.insert(release.to_string(), seen);
    note(places, IMAGES, &images)
}

fn header(runs: &mut dyn Runs, root: &Root) -> Result<Header, String> {
    let output = runs.run(&luks::dump(&root.device), &[])?;
    match output.ok() {
        true => Header::read(&output.text()),
        false => Err(luks::reason(&output.errors())),
    }
}

fn look_at_keys(places: &Places, runs: &mut dyn Runs, root: &Root) -> Result<(), String> {
    let header = header(runs, root)?;
    let keys = Keys {
        uuid: root.uuid.clone(),
        passwords: header.passwords().len(),
        recovery: header.recovery().len(),
        tpm: header.tpm().len(),
    };
    note(places, KEYS, &keys)
}

fn judged(
    places: &Places,
    runs: &mut dyn Runs,
    root: &Root,
    release: &str,
) -> Result<Judged, String> {
    let place = bootimage::path(&places.boot(), release);
    let image = images::read(runs, &place)?;
    let keyboard = images::Keyboard::read(places, runs, &place, &image);
    let words = |problems: &[Problem]| match problems.is_empty() {
        true => String::new(),
        false => bootimage::lacks(release, problems),
    };
    let opens = |tpm: bool| match unlock::needs(places, root, release, tpm) {
        Ok(needs) => words(&image.problems(&needs)),
        Err(why) => why,
    };
    let lacks = opens(false);
    let typed = |splash: bool| match &keyboard {
        _ if !lacks.is_empty() => lacks.clone(),
        Ok(found) => match found.typed(splash) {
            Ok(typed) => words(&[typed.hard, typed.soft].concat()),
            Err(why) => why,
        },
        Err(why) => why.clone(),
    };
    Ok(Judged {
        lacks: typed(true),
        console: typed(false),
        pin: opens(true).is_empty(),
    })
}

fn look_at_images(places: &Places, runs: &mut dyn Runs, root: &Root) -> Result<(), String> {
    let before: Images = noted(places, IMAGES).unwrap_or_default();
    let keyboard = keyboard(places);
    let mut images = Images::new();
    for release in kernels::releases(&places.boot()) {
        let Some((size, changed)) = stamp(&bootimage::path(&places.boot(), &release)) else {
            continue;
        };
        let known = |seen: &&Seen| {
            let same = (seen.size, seen.changed) == (size, changed);
            same && seen.keyboard == keyboard && seen.console.is_some()
        };
        let seen = match before.get(&release).filter(known) {
            Some(seen) => seen.clone(),
            None => {
                let judged = judged(places, runs, root, &release)?;
                Seen {
                    size,
                    changed,
                    lacks: judged.lacks,
                    pin: judged.pin,
                    keyboard: keyboard.clone(),
                    console: Some(judged.console),
                }
            }
        };
        images.insert(release, seen);
    }
    note(places, IMAGES, &images)
}

pub fn look(places: &Places, runs: &mut dyn Runs) -> Result<(), String> {
    let root = match root::find(places) {
        Ok(root) => root,
        Err(Absent::Unknown(what)) => return Err(Absent::Unknown(what).to_string()),
        Err(_) => {
            forget(places, KEYS);
            forget(places, IMAGES);
            return Ok(());
        }
    };
    let keys = look_at_keys(places, runs, &root);
    let named = root::crypttab(places).and_then(|text| root::listed(places, &text, &root));
    let root = named.unwrap_or(root);
    if places.dracut() {
        look_at_images(places, runs, &root)?;
    } else {
        forget(places, IMAGES);
    }
    keys
}
