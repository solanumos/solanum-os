use std::fs::{self, File};
use std::path::Path;

use solanum_common::words::t;

use crate::bootimage::{self, CRYPT, Image, Needs, Problem};
use crate::disk::ran;
use crate::places::Places;
use crate::root::{self, Absent};
use crate::runs::Runs;
use crate::startup::Now;
use crate::{keymap, options, paint, tpm, unlock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Everything,
    AStart,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keyboard {
    pub problems: Vec<Problem>,
    pub on_splash: bool,
    pub note: Option<String>,
}

#[derive(Default)]
struct Asked {
    hard: Vec<Problem>,
    soft: Vec<Problem>,
    note: Option<String>,
}

pub fn read(runs: &mut dyn Runs, image: &Path) -> Result<Image, String> {
    let listed = runs.run(&bootimage::list(image), &[])?;
    let crypttab = runs.run(&bootimage::crypttab(image), &[])?;
    Ok(Image::read(&listed, &crypttab))
}

fn splash_types(places: &Places, image: &Image) -> bool {
    bootimage::splashes(&image.listing)
        && Now::read(places).is_ok_and(|now| options::splash_types(&now.words))
}

pub fn keyboard(
    places: &Places,
    runs: &mut dyn Runs,
    place: &Path,
    image: &Image,
) -> Result<Keyboard, String> {
    let yours = keymap::yours(places)?;
    let on_splash = splash_types(places, image) && keymap::on_splash(&yours)?;
    if !yours.chosen() {
        return Ok(Keyboard::default());
    }
    let wanted = keymap::chosen(runs, &yours)?;
    let note = keymap::typed(&wanted, &yours, on_splash)?;
    let mut file = |name: &str| runs.run(&bootimage::file(place, name), &[]);
    let mut problems = keymap::judged(&image.listing, &yours.written, &wanted, &mut file)?;
    problems.retain(|problem| yours.console || *problem != Problem::Console);
    Ok(Keyboard {
        problems,
        on_splash,
        note,
    })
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
        let keyboard = keyboard(places, runs, place, &image)?;
        for problem in keyboard.problems {
            match keyboard.on_splash == bootimage::only_console(&problem) {
                true => found.soft.push(problem),
                false => found.hard.push(problem),
            }
        }
        found.note = keyboard.note;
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
        let yours = keymap::yours(places)?;
        if yours.chosen() {
            keymap::saved(places, runs, &yours);
        }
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
