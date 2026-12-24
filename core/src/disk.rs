use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;

use solanum_common::events::Kind;
use solanum_common::log;
use solanum_common::run::Output;
use solanum_common::words::t;

use crate::answers;
use crate::keymap;
use crate::luks::{self, Command, Header, Proof, Refusal, Unproven};
use crate::places::Places;
use crate::recovery;
use crate::root::Root;
use crate::runs::{PINS, Runs, Talks};
use crate::tpm::CREDENTIAL;
use crate::unconfirmed;

const TRIES: usize = 3;
const SLOTS: usize = 32;
const COPIES: &str = "luks-header-";
const COPY: &str = "header";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    Left,
    Failed(String),
}

pub type Done<T> = Result<T, Stop>;

pub struct Opened {
    pub secret: String,
    pub proof: Proof,
}

pub struct Disk<'a> {
    pub places: Places,
    pub root: Root,
    pub runs: &'a mut dyn Runs,
    pub talks: &'a mut dyn Talks,
}

impl From<String> for Stop {
    fn from(why: String) -> Stop {
        Stop::Failed(why)
    }
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Stop {
        Stop::Failed(refusal.to_string())
    }
}

pub fn failed(what: &str, why: &str) -> Stop {
    let why = match why.is_empty() {
        true => t("it didn't say why", &[]),
        false => why.to_string(),
    };
    Stop::Failed(t(what, &[&why]))
}

pub fn said(output: &Output) -> String {
    if output.timed_out {
        return t("it took too long", &[]);
    }
    match luks::reason(&format!("{}\n{}", output.text(), output.errors())) {
        why if why.is_empty() => t("it didn't say why", &[]),
        why => why,
    }
}

pub fn ran(runs: &mut dyn Runs, command: &Command, secrets: &[&str]) -> Result<Output, String> {
    let output = runs.run(command, secrets)?;
    match output.ok() {
        true => Ok(output),
        false => Err(t("%s failed: %s", &[&command.program, &said(&output)])),
    }
}

impl Disk<'_> {
    pub fn device(&self) -> String {
        self.root.device.clone()
    }

    pub fn ran(&mut self, command: &Command, secrets: &[&str]) -> Done<Output> {
        Ok(ran(self.runs, command, secrets)?)
    }

    pub fn header(&mut self) -> Done<Header> {
        let output = self.ran(&luks::dump(&self.device()), &[])?;
        Ok(Header::read(&output.text())?)
    }

    pub fn settled(&mut self) -> Done<Header> {
        self.runs.idle()?;
        let header = self.header()?;
        match header.settled {
            true => Ok(header),
            false => Err(Refusal::Unsettled.into()),
        }
    }

    fn test(&mut self, secret: &str) -> Result<Proof, Unproven> {
        let device = self.device();
        let output = self
            .runs
            .run(&luks::test(&device), &[secret])
            .map_err(Unproven::Unchecked)?;
        luks::proven(&device, &output)
    }

    pub fn proved(&mut self, secret: &str) -> Done<Proof> {
        self.test(secret).map_err(|why| match why {
            Unproven::Wrong => Stop::Failed(t("What was added doesn't open the disk", &[])),
            Unproven::Unchecked(why) => failed("The disk couldn't be tried: %s", &why),
        })
    }

    pub fn opened(&mut self, question: &str) -> Done<Opened> {
        let wrong = t("That doesn't open the disk", &[]);
        for _ in 0..TRIES {
            let secret = self.talks.secret(question).unwrap_or_default();
            if secret.is_empty() {
                return Err(Stop::Left);
            }
            match self.test(&secret) {
                Ok(proof) => return Ok(Opened { secret, proof }),
                Err(Unproven::Wrong) => self.talks.say(Kind::Warn, &wrong),
                Err(Unproven::Unchecked(why)) => {
                    return Err(failed("The password couldn't be tried: %s", &why));
                }
            }
        }
        Err(Stop::Failed(t(
            "%s, three times over, so nothing changed",
            &[&wrong],
        )))
    }

    fn copy(&self) -> PathBuf {
        let name = format!("{COPIES}{}", std::process::id());
        self.places.aside().join(name).join(COPY)
    }

    fn copied(&mut self, before: &Header) -> Done<()> {
        let place = self.copy().to_string_lossy().into_owned();
        self.ran(&luks::copy_header(&self.device(), &place), &[])?;
        let output = self.ran(&luks::dump(&place), &[])?;
        match Header::read(&output.text())? == *before {
            true => Ok(()),
            false => Err(Stop::Failed(t(
                "The copy of the disk's header isn't like the disk's own",
                &[],
            ))),
        }
    }

    fn copy_folder(&self) -> Result<(), String> {
        let copy = self.copy();
        let folder = copy.parent().unwrap_or(&copy);
        DirBuilder::new()
            .recursive(true)
            .mode(0o755)
            .create(self.places.aside())
            .and_then(|()| DirBuilder::new().mode(0o700).create(folder))
            .map_err(|error| t("Can't make %s: %s", &[&folder.display(), &error]))
    }

    fn sweep(&self) {
        let entries = fs::read_dir(self.places.aside()).into_iter().flatten();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let left = [(COPIES, COPY), (PINS, CREDENTIAL)];
            if let Some((_, file)) = left.iter().find(|(start, _)| name.starts_with(start)) {
                let _ = fs::remove_file(entry.path().join(file));
                let _ = fs::remove_dir(entry.path());
            }
        }
    }

    fn forget(&mut self) {
        let copy = self.copy();
        let gone = match fs::remove_file(&copy) {
            Err(error) if copy.exists() => Err(error),
            _ => Ok(()),
        };
        if let Err(error) = gone {
            let stays = "A copy of the disk's old header is still at %s: %s. Delete it, since it holds the old keys";
            let words = t(stays, &[&copy.display(), &error]);
            self.talks.say(Kind::Warn, &words);
        }
        if let Some(folder) = copy.parent() {
            let _ = fs::remove_dir(folder);
        }
    }

    fn put_back(&mut self, old: &Opened) -> Result<(), String> {
        let copy = self.copy();
        let place = copy.to_string_lossy().into_owned();
        let restored = self.ran(&luks::put_header_back(&self.device(), &place), &[]);
        if self.test(&old.secret).is_ok() {
            return Ok(());
        }
        let why = match restored {
            Err(Stop::Failed(why)) => why,
            _ => t("the old password doesn't open it", &[]),
        };
        let words = "The disk's header may be damaged: %s. Don't turn this computer off. A copy of the header from before is at %s: keep it on another disk, then run cryptsetup luksHeaderRestore %s --header-backup-file %s";
        Err(t(
            words,
            &[&why, &copy.display(), &self.root.device, &copy.display()],
        ))
    }

    fn undone(&mut self, before: &Header, old: &Opened) -> Result<(), String> {
        let Ok(proof) = self.test(&old.secret) else {
            return self.put_back(old);
        };
        let Ok(now) = self.header() else {
            return self.put_back(old);
        };
        let added = now.added(before);
        if !added.is_empty() {
            let wiped = now
                .wipe(&added, &proof)
                .map_err(Stop::from)
                .and_then(|command| self.ran(&command, &[]));
            if wiped.is_err() {
                return self.put_back(old);
            }
        }
        match self.header() {
            Ok(now) if now == *before => Ok(()),
            _ => self.put_back(old),
        }
    }

    fn unchanged(&mut self, before: &Header, old: &Opened) -> Done<bool> {
        if self.header()? != *before {
            return Ok(false);
        }
        match self.test(&old.secret) {
            Ok(proof) => Ok(proof == old.proof),
            Err(Unproven::Wrong) => Ok(false),
            Err(Unproven::Unchecked(why)) => Err(failed("The disk couldn't be tried: %s", &why)),
        }
    }

    pub fn guarded(
        &mut self,
        before: &Header,
        old: &Opened,
        change: impl FnOnce(&mut Self) -> Done<()>,
    ) -> Done<()> {
        self.runs.begin()?;
        if !self.unchanged(before, old)? {
            let meanwhile = "The disk's keys changed meanwhile, so nothing was done. Try again";
            return Err(Stop::Failed(t(meanwhile, &[])));
        }
        self.sweep();
        self.copy_folder()?;
        if let Err(why) = self.copied(before) {
            self.forget();
            return Err(why);
        }
        let Err(why) = change(self) else {
            self.forget();
            return Ok(());
        };
        if let Err(left) = self.undone(before, old) {
            return Err(Stop::Failed(match why {
                Stop::Left => left,
                Stop::Failed(why) => format!("{why}. {left}"),
            }));
        }
        self.forget();
        Err(why)
    }

    fn unreachable(&mut self, secret: &str) -> Option<char> {
        let yours = keymap::yours(&self.places).ok()?;
        let layout = keymap::chosen(self.runs, &yours).ok()?;
        layout
            .lacks(secret)
            .filter(|_| yours.console && layout.starts_english())
    }

    fn fresh_password(&mut self, old: &str) -> Done<String> {
        let rule = "It needs at least 12 characters, with a capital letter and a sign, in letters your keyboard has before the desktop starts";
        self.talks.say(Kind::Note, &t(rule, &[]));
        for _ in 0..TRIES {
            let first = self.talks.secret(&t("The new disk password", &[]));
            let first = first.filter(|text| !text.is_empty()).ok_or(Stop::Left)?;
            let fault = match first == old {
                true => Some(t("The new password is the one you have", &[])),
                false => answers::lock_fault(&first, &first)
                    .map(|fault| fault.words)
                    .or_else(|| self.unreachable(&first).map(keymap::untypable)),
            };
            if let Some(fault) = fault {
                self.talks.say(Kind::Warn, &fault);
                continue;
            }
            let again = self
                .talks
                .secret(&t("The new disk password once more", &[]));
            if again.ok_or(Stop::Left)? == first {
                return Ok(first);
            }
            self.talks
                .say(Kind::Warn, &t("The two passwords differ", &[]));
        }
        Err(Stop::Failed(t(
            "There's no new password after three tries, so nothing changed",
            &[],
        )))
    }

    pub fn wiped(&mut self, gone: &[u32], proof: &Proof) -> Done<()> {
        if gone.is_empty() {
            return Ok(());
        }
        let wipe = self.header()?.wipe(gone, proof)?;
        self.ran(&wipe, &[])?;
        Ok(())
    }

    fn shut(&mut self, secret: &str, proof: &Proof) -> Done<()> {
        for _ in 0..SLOTS {
            match self.test(secret) {
                Ok(still) => self.wiped(&[still.slot()], proof)?,
                Err(Unproven::Wrong) => return Ok(()),
                Err(Unproven::Unchecked(why)) => {
                    return Err(failed("The disk couldn't be tried: %s", &why));
                }
            }
        }
        Err(Stop::Failed(t("The old password still opens it", &[])))
    }

    pub fn password(&mut self) -> Done<()> {
        let before = self.settled()?;
        let old = self.opened(&t("The disk password you have, or the recovery key", &[]))?;
        let gone = before.replaced(&old.proof)?;
        let new = self.fresh_password(&old.secret)?;
        self.talks
            .say(Kind::Busy, &t("Changing the disk password", &[]));
        self.guarded(&before, &old, |disk| {
            let add = luks::add_password(&disk.device());
            disk.ran(&add, &[&old.secret, &new])?;
            let proof = disk.proved(&new)?;
            disk.wiped(&gone, &proof)?;
            if gone.contains(&old.proof.slot()) {
                disk.shut(&old.secret, &proof)?;
            }
            disk.proved(&new).map(drop)
        })?;
        let done = "The new disk password opens the disk from the next start";
        self.talks.say(Kind::Ok, &t(done, &[]));
        Ok(())
    }

    fn kept(&mut self, key: &str) -> Done<()> {
        let last = key.rsplit('-').next().unwrap_or(key);
        let question = t(
            "Your recovery key: %s Write it down in small letters with its dashes, and keep it off this computer. Then type its last eight letters",
            &[&key],
        );
        for _ in 0..TRIES {
            let typed = self.talks.typed(&question).ok_or(Stop::Left)?;
            if typed.trim().to_lowercase().rsplit('-').next() == Some(last) {
                return Ok(());
            }
            let wrong = t("Those aren't the key's last eight letters", &[]);
            self.talks.say(Kind::Warn, &wrong);
        }
        Err(Stop::Failed(t(
            "The new recovery key wasn't typed back, so it was taken away again",
            &[],
        )))
    }

    pub fn make_key(&mut self) -> Done<()> {
        let before = self.settled()?;
        let old = self.opened(&t("The disk password", &[]))?;
        self.talks.say(Kind::Busy, &t("Making a recovery key", &[]));
        if !before.recovery().is_empty() {
            let until = "The recovery key you have works until you've typed back the new one";
            self.talks.say(Kind::Note, &t(until, &[]));
        }
        self.guarded(&before, &old, |disk| {
            let add = luks::add_recovery(&disk.device());
            let output = disk.ran(&add, &[&old.secret])?;
            let text = output.text();
            let key = recovery::found(&text)
                .ok_or_else(|| t("%s showed no recovery key", &[&add.program]))?;
            let proof = disk.proved(key)?;
            disk.kept(key)?;
            disk.wiped(&before.recovery(), &proof)?;
            disk.proved(key).map(drop)
        })?;
        let done = match before.recovery().is_empty() {
            true => "The recovery key opens the disk whenever its password is asked for",
            false => "The new recovery key opens the disk, and the old one no longer does",
        };
        self.talks.say(Kind::Ok, &t(done, &[]));
        self.confirmed();
        Ok(())
    }

    fn confirmed(&self) {
        if let Err(why) = unconfirmed::clear(&self.places) {
            log::warn(format_args!(
                "the mark of an unconfirmed recovery key stays: {why}"
            ));
        }
    }

    pub fn remove_key(&mut self) -> Done<()> {
        let before = self.settled()?;
        let gone = before.recovery();
        if gone.is_empty() {
            let none = t("This disk has no recovery key", &[]);
            self.talks.say(Kind::Skip, &none);
            self.confirmed();
            return Ok(());
        }
        let old = self.opened(&t("The disk password", &[]))?;
        if gone.contains(&old.proof.slot()) {
            let itself = "That's the recovery key. Type the disk password, which has to open the disk once the key is gone";
            return Err(Stop::Failed(t(itself, &[])));
        }
        self.guarded(&before, &old, |disk| {
            disk.wiped(&gone, &old.proof)?;
            disk.proved(&old.secret).map(drop)
        })?;
        let done = t("The recovery key no longer opens the disk", &[]);
        self.talks.say(Kind::Ok, &done);
        self.confirmed();
        Ok(())
    }

    pub fn check_key(&mut self) -> Done<()> {
        if self.header()?.recovery().is_empty() {
            return Err(Stop::Failed(t("This disk has no recovery key", &[])));
        }
        let question = t("Your recovery key, as you'd type it at the start", &[]);
        let key = self.talks.secret(&question).unwrap_or_default();
        let key = key.trim();
        if key.is_empty() {
            return Err(Stop::Left);
        }
        if !recovery::valid(key) {
            let shape =
                "A recovery key is eight groups of eight small letters, with a dash between them";
            return Err(Stop::Failed(t(shape, &[])));
        }
        match self.test(key) {
            Ok(_) => {
                let good = t("This recovery key opens the disk", &[]);
                self.talks.say(Kind::Ok, &good);
                self.confirmed();
                Ok(())
            }
            Err(Unproven::Wrong) => Err(Stop::Failed(t(
                "This recovery key doesn't open the disk",
                &[],
            ))),
            Err(Unproven::Unchecked(why)) => Err(failed("The key couldn't be tried: %s", &why)),
        }
    }
}
