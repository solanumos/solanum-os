use std::fs::{self, File};
use std::path::Path;

use solanum_common::events::Kind;
use solanum_common::words::t;

use crate::bootimage::{self, CRYPT, Image, Lock, Needs};
use crate::disk::{Disk, Done, Stop, failed, said};
use crate::luks::{Header, Kind as Way};
use crate::places::Places;
use crate::root::{self, Root};
use crate::runs::Runs;
use crate::tpm;

const TRIES: usize = 3;

pub fn missing(places: &Places) -> Option<String> {
    if !places.tpm().exists() {
        let none = "This computer has no TPM 2.0, or it's turned off in the firmware";
        return Some(t(none, &[]));
    }
    if !places.dracut() {
        let other =
            "TPM unlock needs dracut to make the boot images, and another program makes them here";
        return Some(t(other, &[]));
    }
    let tools = places.tpm_tools();
    (!tools.exists()).then(|| t("TPM unlock needs the package %s", &[&"tpm2-tools"]))
}

pub fn unnamed(crypttab: &str, root: &Root) -> Option<String> {
    let fields = root::line(crypttab, &root.mapper)?;
    let words = "TPM unlock needs the disk's UUID in /etc/crypttab, or the start asks for the password: write UUID=%s there in place of %s";
    (!root::by_uuid(&fields, &root.uuid)).then(|| t(words, &[&root.uuid, &fields[1]]))
}

pub fn needs(places: &Places, root: &Root, release: &str, tpm: bool) -> Result<Needs, String> {
    let disk = places.blocks().join(root.block());
    let names = [CRYPT, root.filesystem.as_str()];
    let mut modules = bootimage::wanted(&places.modules(), release, &names, &disk)?;
    if tpm {
        let driver = places.tpm_driver();
        modules.extend(bootimage::wanted(&places.modules(), release, &[], &driver)?);
    }
    Ok(Needs {
        release: release.to_string(),
        modules,
        lock: Some(Lock {
            mapper: root.mapper.clone(),
            uuid: root.uuid.clone(),
            tpm,
        }),
    })
}

pub fn read(runs: &mut dyn Runs, image: &Path) -> Result<Image, String> {
    let listed = runs.run(&bootimage::list(image), &[])?;
    let crypttab = runs.run(&bootimage::crypttab(image), &[])?;
    Ok(Image::read(&listed, &crypttab))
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

impl Disk<'_> {
    fn made(&mut self, needs: &Needs) -> Done<()> {
        let build = bootimage::rebuild(&self.places.boot(), &needs.release);
        self.ran(&build.make, &[])?;
        let problems = read(self.runs, &build.fresh)?.problems(needs);
        if !problems.is_empty() {
            let why = bootimage::lacks(&needs.release, &problems);
            return Err(Stop::Failed(why));
        }
        Ok(renamed(&build.fresh, &build.image)?)
    }

    fn sweep_images(&self) {
        for image in bootimage::unfinished(&self.places.boot()) {
            let _ = fs::remove_file(image);
        }
    }

    pub fn image(&mut self, release: &str, tpm: bool) -> Done<()> {
        if !self.places.dracut() {
            let other = "The boot images here aren't made by dracut";
            return Err(Stop::Failed(t(other, &[])));
        }
        self.runs.without_apt()?;
        let words = t("Building the boot image for %s", &[&release]);
        self.talks.say(Kind::Busy, &words);
        let needs = needs(&self.places, &self.root, release, tpm)?;
        self.sweep_images();
        let made = self.made(&needs);
        self.sweep_images();
        made
    }

    pub fn rebuilt(&mut self, release: &str) -> Done<()> {
        self.runs.without_apt()?;
        let tpm = tpm::unlocks(&self.crypttab()?, &self.root.mapper);
        self.image(release, tpm)?;
        let done = "The boot image for %s is built again, and holds what the start needs";
        self.talks.say(Kind::Ok, &t(done, &[&release]));
        Ok(())
    }

    fn crypttab(&self) -> Done<String> {
        let place = self.places.crypttab();
        let text = fs::read_to_string(&place)
            .map_err(|error| t("Can't read %s: %s", &[&place.display(), &error]))?;
        root::listed(&self.places, &text, &self.root)?;
        Ok(text)
    }

    fn write_crypttab(&self, text: &str) -> Result<(), String> {
        let place = self.places.crypttab();
        solanum_common::fs::write(&place, text.as_bytes())
            .map_err(|error| t("Can't write %s: %s", &[&place.display(), &error]))
    }

    fn fresh_pin(&mut self) -> Done<String> {
        let advice = "With Secure Boot off, the PIN alone keeps out whoever has this computer: use words rather than a short number";
        self.talks.say(Kind::Note, &t(advice, &[]));
        for _ in 0..TRIES {
            let first = self.talks.secret(&t("A new PIN for the start", &[]));
            let first = first.filter(|text| !text.is_empty()).ok_or(Stop::Left)?;
            if let Some(fault) = tpm::pin_fault(&first) {
                self.talks.say(Kind::Warn, &fault);
                continue;
            }
            let again = self.talks.secret(&t("The PIN once more", &[]));
            if again.ok_or(Stop::Left)? == first {
                return Ok(first);
            }
            self.talks.say(Kind::Warn, &t("The two PINs differ", &[]));
        }
        Err(Stop::Failed(t(
            "There's no PIN after three tries, so nothing changed",
            &[],
        )))
    }

    fn enrolled(&mut self, before: &Header, secret: &str, pin: &str) -> Done<Vec<u32>> {
        let enrol = tpm::enrol(&self.device());
        let output = self.runs.enrol(&enrol, secret, pin)?;
        if !output.ok() {
            let words = "The TPM didn't take a key to the disk: %s";
            return Err(failed(words, &said(&output)));
        }
        let now = self.header()?;
        let added = now.added(before);
        let asks = |number: &u32| {
            let slot = now.slots.iter().find(|slot| slot.number == *number);
            slot.is_some_and(|slot| slot.kind == Way::Tpm { pin: true })
        };
        let older = now.tpm().into_iter().filter(|slot| !added.contains(slot));
        match added.len() == 1 && added.iter().all(asks) {
            true => Ok(older.collect()),
            false => Err(Stop::Failed(t(
                "The TPM's key isn't in the disk's header with a PIN",
                &[],
            ))),
        }
    }

    pub fn tpm_on(&mut self, release: &str) -> Done<()> {
        let before = self.settled()?;
        let text = self.crypttab()?;
        let on = tpm::crypttab(&text, &self.root.mapper, true)
            .ok_or_else(|| t("/etc/crypttab has no line for %s", &[&self.root.mapper]))?;
        if let Some(why) = unnamed(&text, &self.root) {
            return Err(Stop::Failed(why));
        }
        let old = self.opened(&t("The disk password", &[]))?;
        let pin = self.fresh_pin()?;
        self.runs.without_apt()?;
        self.talks
            .say(Kind::Busy, &t("Giving the TPM a key to the disk", &[]));
        self.guarded(&before, &old, |disk| {
            let older = disk.enrolled(&before, &old.secret, &pin)?;
            disk.wiped(&older, &old.proof)?;
            disk.proved(&old.secret)?;
            disk.write_crypttab(&on)?;
            let Err(why) = disk.image(release, true) else {
                return Ok(());
            };
            Err(match (disk.write_crypttab(&text), why) {
                (Err(left), Stop::Failed(why)) => Stop::Failed(format!("{why}. {left}")),
                (_, why) => why,
            })
        })?;
        let done =
            "From the next start with %s, type your PIN. The disk password still opens the disk";
        self.talks.say(Kind::Ok, &t(done, &[&release]));
        Ok(())
    }

    pub fn tpm_off(&mut self, release: &str) -> Done<()> {
        let before = self.settled()?;
        let text = self.crypttab()?;
        let off = tpm::crypttab(&text, &self.root.mapper, false).unwrap_or_else(|| text.clone());
        if before.tpm().is_empty() && off == text {
            self.talks
                .say(Kind::Skip, &t("TPM unlock is off already", &[]));
            return Ok(());
        }
        let old = self.opened(&t("The disk password", &[]))?;
        self.runs.without_apt()?;
        self.talks
            .say(Kind::Busy, &t("Taking the TPM's key away", &[]));
        self.guarded(&before, &old, |disk| {
            disk.wiped(&before.tpm(), &old.proof)?;
            disk.proved(&old.secret).map(drop)
        })?;
        let rest = match off == text {
            true => Ok(()),
            false => self
                .write_crypttab(&off)
                .map_err(Stop::from)
                .and_then(|()| self.image(release, false)),
        };
        if let Err(Stop::Failed(why)) = rest {
            let words = "The TPM's key is gone, and the disk password opens the disk from the next start. But the boot image wasn't built again, so it still looks for the TPM first: %s";
            return Err(Stop::Failed(t(words, &[&why])));
        }
        let done = "From the next start, type the disk password";
        self.talks.say(Kind::Ok, &t(done, &[]));
        Ok(())
    }
}
