use std::fs::{self, File};
use std::path::Path;

use solanum_common::words::t;

use crate::bootimage::{self, Image, Needs, Problem};
use crate::disk::ran;
use crate::places::Places;
use crate::root::{self, Absent};
use crate::runs::Runs;
use crate::{keymap, paint, tpm, unlock};

pub fn read(runs: &mut dyn Runs, image: &Path) -> Result<Image, String> {
    let listed = runs.run(&bootimage::list(image), &[])?;
    let crypttab = runs.run(&bootimage::crypttab(image), &[])?;
    Ok(Image::read(&listed, &crypttab))
}

pub fn keyboard(
    places: &Places,
    runs: &mut dyn Runs,
    place: &Path,
    image: &Image,
) -> Result<Vec<Problem>, String> {
    let Some(yours) = keymap::yours(places)? else {
        return Ok(Vec::new());
    };
    let wanted = keymap::typed(runs, &yours.settings)?;
    if let Some(why) = keymap::mute(&wanted, &yours.settings) {
        return Err(why);
    }
    let mut file = |name: &str| runs.run(&bootimage::file(place, name), &[]);
    let mut problems = keymap::judged(&image.listing, &yours.written, &wanted, &mut file)?;
    problems.retain(|problem| yours.console || *problem != Problem::Console);
    Ok(problems)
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

fn made(places: &Places, runs: &mut dyn Runs, needs: &Needs) -> Result<(), String> {
    if root::encrypted(places) {
        if let Some(yours) = keymap::yours(places)? {
            keymap::saved(places, runs, &yours);
        }
    }
    let build = bootimage::rebuild(&places.boot(), &needs.release);
    ran(runs, &build.make, &[])?;
    let image = read(runs, &build.fresh)?;
    let mut problems = image.problems(needs);
    if problems.is_empty() && root::encrypted(places) {
        problems = image.without(&bootimage::LOCK);
        problems.extend(keyboard(places, runs, &build.fresh, &image)?);
    }
    if problems.is_empty() {
        problems = image.without(paint::pieces(places));
    }
    match problems.is_empty() {
        true => renamed(&build.fresh, &build.image),
        false => Err(bootimage::lacks(&needs.release, &problems)),
    }
}

fn sweep(places: &Places) {
    for image in bootimage::unfinished(&places.boot()) {
        let _ = fs::remove_file(image);
    }
}

pub fn build(places: &Places, runs: &mut dyn Runs, needs: &Needs) -> Result<(), String> {
    if !places.dracut() {
        let other = "The boot images here aren't made by dracut";
        return Err(t(other, &[]));
    }
    runs.without_apt()?;
    sweep(places);
    let made = made(places, runs, needs);
    sweep(places);
    made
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
        let place = places.crypttab();
        let crypttab = fs::read_to_string(&place)
            .map_err(|error| t("Can't read %s: %s", &[&place.display(), &error]))?;
        root::listed(places, &crypttab, &root)?;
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
    let used: Vec<String> = root::modules(places).into_iter().collect();
    let used: Vec<&str> = used.iter().map(String::as_str).collect();
    Ok(Needs {
        release: release.to_string(),
        modules: bootimage::wanted(&places.modules(), release, &used, Path::new("/"))?,
        lock: None,
    })
}
