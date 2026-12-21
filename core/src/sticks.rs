use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use solanum_common::words::t;

use crate::answers;
use crate::commands::{self, Command};
use crate::disks::{Disks, Stick};
use crate::hands::Hands;
use crate::recovery;

pub const FOLDER: &str = "/run/solanum/stick";
const SHOWN: u32 = 0o644;
const PRIVATE: u32 = 0o600;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Save {
    pub stick: String,
    pub id: String,
    pub target: String,
    pub host: String,
    pub key: String,
}

pub struct Paper {
    pub name: String,
    pub data: Vec<u8>,
    pub mode: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
}

impl Moment {
    pub fn now() -> Moment {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let time = since.map_or(0, |since| since.as_secs() as libc::time_t);
        let mut parts: libc::tm = unsafe { std::mem::zeroed() };
        unsafe { libc::localtime_r(&time, &mut parts) };
        Moment {
            year: parts.tm_year + 1900,
            month: parts.tm_mon + 1,
            day: parts.tm_mday,
            hour: parts.tm_hour,
            minute: parts.tm_min,
            second: parts.tm_sec,
        }
    }

    fn stamp(self) -> String {
        let (day, time) = (self.year * 10_000 + self.month * 100 + self.day, self.hour);
        format!("{day:08}-{time:02}{:02}{:02}", self.minute, self.second)
    }

    fn shown(self) -> String {
        let Moment {
            year, month, day, ..
        } = self;
        format!(
            "{year}-{month:02}-{day:02} {:02}:{:02}",
            self.hour, self.minute
        )
    }
}

impl Paper {
    pub fn key(asked: &Save, now: Moment) -> Result<Paper, String> {
        if !recovery::valid(&asked.key) {
            return Err(t("That isn't a recovery key", &[]));
        }
        if let Some(fault) = answers::host_fault(&asked.host) {
            return Err(fault.words);
        }
        let title = t("SolanumOS recovery key", &[]);
        let how = t(
            "Type it in small letters, with its dashes, wherever the disk password is asked for.",
            &[],
        );
        let (host, key) = (&asked.host, &asked.key);
        let text = format!("{title} · {host} · {}\n\n{key}\n\n{how}\n", now.shown());
        Ok(Paper {
            name: format!("solanum-recovery-key-{host}-{}.txt", now.stamp()),
            data: text.into_bytes(),
            mode: PRIVATE,
        })
    }

    pub fn log(packed: &Path, now: Moment) -> Result<Paper, String> {
        let data = fs::read(packed).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => t("There's no log of a stopped install here", &[]),
            _ => t("Can't read %s: %s", &[&packed.display(), &error]),
        })?;
        let name = format!("solanum-install-{}.zip", now.stamp());
        Ok(Paper {
            name,
            data,
            mode: SHOWN,
        })
    }

    pub fn write(&self, folder: &Path) -> io::Result<()> {
        let path = folder.join(&self.name);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(self.mode);
        let mut file = options.open(&path)?;
        let written = file.write_all(&self.data).and_then(|()| file.sync_all());
        if written.is_err() {
            let _ = fs::remove_file(&path);
        }
        written
    }
}

pub fn list(target: &str) -> Result<Vec<Stick>, String> {
    Ok(Disks::read()?.sticks(target))
}

pub fn find(disks: &Disks, asked: &Save) -> Result<Stick, String> {
    let sticks = disks.sticks(&asked.target).into_iter();
    let mut same = sticks.filter(|stick| stick.path == asked.stick && stick.id == asked.id);
    same.next().ok_or_else(|| {
        let gone =
            "That stick isn't there any more, or it can't take a file. Look at the sticks again";
        t(gone, &[])
    })
}

fn ran(hands: &mut dyn Hands, command: &Command) -> Result<(), String> {
    let output = hands.run(command, None, &mut |_| {})?;
    let errors = output.errors();
    match output.ok() {
        true => Ok(()),
        false => Err(errors.trim().lines().last().unwrap_or_default().to_string()),
    }
}

pub fn keep(
    hands: &mut dyn Hands,
    stick: &Stick,
    folder: &Path,
    paper: &Paper,
) -> Result<(), String> {
    let (name, place) = (&stick.name, folder.to_string_lossy());
    let failed = |words: &str, why: &dyn std::fmt::Display| t(words, &[name, why]);
    fs::create_dir_all(folder).map_err(|error| failed("%s can't be opened: %s", &error))?;
    ran(hands, &commands::mount_stick(stick, &place))
        .map_err(|why| failed("%s can't be opened: %s", &why))?;
    let written = paper.write(folder);
    let closed = ran(hands, &commands::unmount_stick(&place));
    written.map_err(|error| failed("Nothing was saved to %s: %s", &error))?;
    let words =
        "The file is on %s, but the stick is still open: take it out only after the restart (%s)";
    closed.map_err(|why| failed(words, &why))
}
