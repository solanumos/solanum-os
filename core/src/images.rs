use std::fs::{self, File};
use std::path::Path;

use solanum_common::words::t;

use crate::bootimage::{self, CRYPT, Image, Needs, Problem};
use crate::disk::ran;
use crate::kernels;
use crate::keymap::{self, Keymap, Yours};
use crate::places::Places;
use crate::root::{self, Absent};
use crate::runs::Runs;
use crate::startup::{self, Now};
use crate::{options, paint, tpm, unlock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Everything,
    AStart,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keyboard {
    yours: Yours,
    keymap: Option<Keymap>,
    problems: Vec<Problem>,
    splashes: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub hard: Vec<Problem>,
    pub soft: Vec<Problem>,
    pub note: Option<String>,
}

pub fn read(runs: &mut dyn Runs, image: &Path) -> Result<Image, String> {
    let listed = runs.run(&bootimage::list(image), &[])?;
    let crypttab = runs.run(&bootimage::crypttab(image), &[])?;
    Ok(Image::read(&listed, &crypttab))
}

pub fn splash_types(places: &Places) -> bool {
    Now::read(places).is_ok_and(|now| options::splash_types(&now.words))
}

impl Keyboard {
    pub fn read(
        places: &Places,
        runs: &mut dyn Runs,
        place: &Path,
        image: &Image,
    ) -> Result<Keyboard, String> {
        let yours = keymap::yours(places)?;
        let listing = &image.listing;
        let (keymap, mut problems) = match yours.chosen() {
            true => {
                let keymap = keymap::chosen(runs, &yours)?;
                let mut file = |name: &str| runs.run(&bootimage::file(place, name), &[]);
                let found = keymap::judged(listing, &yours.written, &keymap, &mut file)?;
                (Some(keymap), found)
            }
            false => keymap::left(runs, place, listing, &yours)?,
        };
        problems.retain(|problem| yours.console || *problem != Problem::Console);
        Ok(Keyboard {
            splashes: bootimage::splashes(listing),
            problems,
            keymap,
            yours,
        })
    }

    pub fn typed(&self, splash: bool) -> Result<Asked, String> {
        let on_splash = splash && self.splashes && keymap::on_splash(&self.yours)?;
        let trifle = |problem: &Problem| on_splash == bootimage::only_console(problem);
        let (soft, hard) = self.problems.iter().cloned().partition(trifle);
        let note = match &self.keymap {
            Some(keymap) if self.yours.chosen() || !on_splash => {
                keymap::typed(keymap, &self.yours, on_splash)?
            }
            _ => None,
        };
        Ok(Asked { hard, soft, note })
    }
}

pub fn stays(splash: bool, why: &str) -> String {
    let words = match splash {
        true => "The splash stays off. %s",
        false => {
            "The splash stays, since the console would ask for the disk password without it. %s"
        }
    };
    t(words, &[&why])
}

pub fn lacking(
    places: &Places,
    runs: &mut dyn Runs,
    splash: bool,
) -> Result<Option<String>, String> {
    if !root::encrypted(places) || !places.dracut() {
        return Ok(None);
    }
    let release = kernels::read(places)?.starting().unwrap_or_default();
    let place = bootimage::path(&places.boot(), &release);
    if !place.is_file() {
        return Ok(None);
    }
    let image = read(runs, &place)?;
    let read = Keyboard::read(places, runs, &place, &image);
    let typed = read.and_then(|found| Ok((found.yours.console, found.typed(splash)?)));
    let (known, typed) = typed.map_err(|why| stays(splash, &why))?;
    let older = !known && typed.soft.contains(&Problem::Splash);
    Ok((older || !typed.hard.is_empty()).then_some(release))
}

fn renamed(fresh: &Path, image: &Path) -> Result<(), String> {
    File::open(fresh)
        .and_then(|file| file.sync_all())
        .and_then(|()| fs::rename(fresh, image))
        .map_err(|error| t("Can't put %s in place: %s", &[&image.display(), &error]))?;
    if let Some(folder) = image.parent().and_then(|folder| File::open(folder).ok()) {
        let _ = folder.sync_all();
    }
    Ok(())
}

fn asked(
    places: &Places,
    runs: &mut dyn Runs,
    needs: &Needs,
    place: &Path,
) -> Result<Asked, String> {
    let image = read(runs, place)?;
    let mut found = Asked {
        hard: image.problems(needs),
        ..Asked::default()
    };
    if !found.hard.is_empty() {
        return Ok(found);
    }
    if root::encrypted(places) {
        found.hard.extend(image.shut(&root::locks(places)));
        found.hard.extend(image.without(&bootimage::LOCK));
        let keyboard = Keyboard::read(places, runs, place, &image)?;
        let typed = keyboard.typed(splash_types(places)).map_err(|why| {
            let words = "%s. Or turn the splash on, where it can be typed: solanum-boot splash on";
            match keyboard.typed(true).is_ok() && startup::could_splash(places) {
                true => t(words, &[&why]),
                false => why,
            }
        })?;
        found.hard.extend(typed.hard);
        found.soft.extend(typed.soft);
        found.note = typed.note;
    }
    if found.soft.is_empty() {
        found.soft.extend(image.without(paint::pieces(places)));
    }
    Ok(found)
}

fn made(
    places: &Places,
    runs: &mut dyn Runs,
    needs: &Needs,
    wants: Wants,
) -> Result<Option<String>, String> {
    if root::encrypted(places) {
        keymap::saved(places, runs, &keymap::yours(places)?);
    }
    let build = bootimage::rebuild(&places.boot(), &needs.release);
    ran(runs, &build.make, &[])?;
    let Asked { hard, soft, note } = asked(places, runs, needs, &build.fresh)?;
    let lacks = |problems: &[Problem]| bootimage::lacks(&needs.release, problems);
    if !hard.is_empty() {
        return Err(lacks(&[hard, soft].concat()));
    }
    if !soft.is_empty() && wants == Wants::Everything {
        return Err(lacks(&soft));
    }
    renamed(&build.fresh, &build.image)?;
    let trifles = (!soft.is_empty()).then(|| lacks(&soft));
    let words: Vec<String> = trifles.into_iter().chain(note).collect();
    Ok((!words.is_empty()).then(|| words.join("\n")))
}

fn sweep(places: &Places) {
    for image in bootimage::unfinished(&places.boot()) {
        let _ = fs::remove_file(image);
    }
}

pub fn build_for(
    places: &Places,
    runs: &mut dyn Runs,
    needs: &Needs,
    wants: Wants,
) -> Result<Option<String>, String> {
    if !places.dracut() {
        let other = "The boot images here aren't made by dracut";
        return Err(t(other, &[]));
    }
    runs.without_apt()?;
    sweep(places);
    let made = made(places, runs, needs, wants);
    sweep(places);
    made
}

pub fn build(
    places: &Places,
    runs: &mut dyn Runs,
    needs: &Needs,
) -> Result<Option<String>, String> {
    build_for(places, runs, needs, Wants::Everything)
}

pub fn needs(places: &Places, release: &str) -> Result<Needs, String> {
    let root = match root::find(places) {
        Ok(root) => Some(root),
        Err(Absent::Unknown(what)) if !root::elsewhere(places) => {
            return Err(Absent::Unknown(what).to_string());
        }
        Err(_) => None,
    };
    if let Some(root) = root {
        let crypttab = root::crypttab(places)?;
        let root = root::listed(places, &crypttab, &root)?;
        let tpm = tpm::unlocks(&crypttab, &root.mapper);
        return unlock::needs(places, &root, release, tpm);
    }
    if root::elsewhere(places) {
        return Ok(Needs {
            release: release.to_string(),
            modules: Vec::new(),
            lock: None,
        });
    }
    let mut used = root::modules(places);
    if root::encrypted(places) {
        used.insert(CRYPT.to_string());
    }
    let used: Vec<String> = used.into_iter().collect();
    let names: Vec<&str> = used.iter().map(String::as_str).collect();
    let modules = bootimage::wanted(&places.modules(), release, &names, Path::new("/"))?;
    bootimage::kernel_has(places, release, &used)?;
    Ok(Needs {
        release: release.to_string(),
        modules,
        lock: None,
    })
}
