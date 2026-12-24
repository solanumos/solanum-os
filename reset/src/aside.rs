use std::ffi::CString;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use solanum_common::words::t;
use solanum_common::{fs as files, log, paths};

use crate::time;

const RECORD: &str = "record.json";
const MOST: u64 = 4 << 20;
pub const DAYS: i64 = 30;
const DAY: i64 = 24 * 60 * 60;
const TRIES: u32 = 100;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub struct Record {
    pub at: i64,
    pub tools: Vec<String>,
    pub moved: Vec<String>,
    #[serde(default)]
    pub units: Vec<String>,
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub settings: Vec<[String; 3]>,
    #[serde(default)]
    pub replaced: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub folder: PathBuf,
    pub record: Record,
}

pub fn folder() -> PathBuf {
    paths::home().join(".local/share/solanum/reset")
}

fn made(folder: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

pub fn lock() -> Result<File, String> {
    let failed = |error: io::Error| {
        let folder = folder();
        t("%s can't be written: %s", &[&folder.display(), &error])
    };
    made(&folder()).map_err(failed)?;
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(folder().join(".lock"))
        .map_err(failed)?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(t("Another reset is running, so nothing changed", &[]));
    }
    Ok(file)
}

pub fn kept() -> Vec<Kept> {
    let entries = fs::read_dir(folder()).into_iter().flatten().flatten();
    let mut all: Vec<Kept> = entries
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let folder = entry.path();
            let text = files::read_text(&folder.join(RECORD), MOST).ok()?;
            let record = serde_json::from_str(&text).ok()?;
            Some(Kept { folder, record })
        })
        .collect();
    all.sort_by(|a, b| (a.record.at, &a.folder).cmp(&(b.record.at, &b.folder)));
    all
}

pub fn last() -> Option<Kept> {
    kept().into_iter().rfind(|kept| !kept.record.replaced)
}

fn renamed(from: &Path, to: &Path) -> io::Result<()> {
    let [old, new] = [from, to].map(|path| CString::new(path.as_os_str().as_bytes()));
    let (old, new) = (old?, new?);
    let done = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            old.as_ptr(),
            libc::AT_FDCWD,
            new.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if done == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EINVAL | libc::ENOSYS) if to.symlink_metadata().is_err() => fs::rename(from, to),
        _ => Err(error),
    }
}

fn inside(home: &Path, path: &Path) -> io::Result<bool> {
    let folder = path.parent().unwrap_or(home);
    Ok(fs::canonicalize(folder)?.starts_with(fs::canonicalize(home)?))
}

fn linked(home: &Path, path: &str) -> Option<String> {
    let link = Path::new(path).ancestors().skip(1).find(|folder| {
        let meta = home.join(folder).symlink_metadata();
        !folder.as_os_str().is_empty() && meta.is_ok_and(|meta| meta.file_type().is_symlink())
    })?;
    Some(t(
        "%s stays where it is: ~/%s is a link",
        &[&path, &link.display()],
    ))
}

fn shift(from: &Path, to: &Path, path: &str) -> Result<(), String> {
    let home = paths::home();
    if let Some(why) = linked(&home, path) {
        return Err(why);
    }
    let failed = |error: io::Error| {
        t(
            "%s stays where it is: %s",
            &[&from.strip_prefix(&home).unwrap_or(from).display(), &error],
        )
    };
    let parent = to.parent().unwrap_or(&home);
    made(parent).map_err(failed)?;
    if !inside(&home, from).map_err(failed)? || !inside(&home, to).map_err(failed)? {
        return Err(t(
            "%s stays where it is: a link leads out of your home there",
            &[&from.strip_prefix(&home).unwrap_or(from).display()],
        ));
    }
    renamed(from, to).map_err(failed)
}

impl Kept {
    pub fn start(mut record: Record) -> Result<Kept, String> {
        record.at = time::now();
        let stamp = time::stamp(record.at);
        let failed = |error: io::Error| {
            let folder = folder();
            t("%s can't be written: %s", &[&folder.display(), &error])
        };
        for copy in 1..=TRIES {
            let name = match copy {
                1 => stamp.clone(),
                _ => format!("{stamp}-{copy}"),
            };
            let folder = folder().join(name);
            match DirBuilder::new().mode(0o700).create(&folder) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                done => done.map_err(failed)?,
            }
            let kept = Kept { folder, record };
            kept.write().map_err(failed)?;
            return Ok(kept);
        }
        Err(t("%s holds too many resets of this second", &[&stamp]))
    }

    fn write(&self) -> io::Result<()> {
        let text = serde_json::to_string_pretty(&self.record)?;
        files::install(&self.folder.join(RECORD), text.as_bytes(), 0o600)
    }

    pub fn home(&self) -> PathBuf {
        self.folder.join("home")
    }

    fn place(&self, path: &str) -> PathBuf {
        self.home().join(path)
    }

    pub fn take(&self) -> Vec<String> {
        let home = paths::home();
        let each = |path: &String| shift(&home.join(path), &self.place(path), path).err();
        self.record.moved.iter().filter_map(each).collect()
    }

    pub fn held(&self) -> Vec<String> {
        let here = |path: &&String| self.place(path).symlink_metadata().is_ok();
        self.record.moved.iter().filter(here).cloned().collect()
    }

    pub fn give(&self) -> Vec<String> {
        let home = paths::home();
        let each = |path: &String| shift(&self.place(path), &home.join(path), path).err();
        self.held().iter().filter_map(each).collect()
    }

    pub fn forget(&self) -> io::Result<()> {
        fs::remove_dir_all(&self.folder)
    }

    fn old(&self, now: i64) -> bool {
        self.record.at > 0 && now - self.record.at > DAYS * DAY
    }
}

pub fn tidy(keep: Option<&Path>) {
    let now = time::now();
    let gone = |kept: &&Kept| kept.old(now) && Some(kept.folder.as_path()) != keep;
    for kept in kept().iter().filter(gone) {
        if let Err(error) = kept.forget() {
            log::warn(format_args!("{} stays: {error}", kept.folder.display()));
        }
    }
}
