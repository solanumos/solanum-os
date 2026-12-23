use std::fs::{self, File, OpenOptions};
use std::io;
use std::iter;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::thread;
use std::time::{Duration, Instant};

use solanum_common::apt::Run;
use solanum_common::words::t;

use crate::places::Places;

pub const WAIT: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(250);

fn take(file: &File) -> io::Result<bool> {
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as libc::c_short;
    lock.l_whence = libc::SEEK_SET as libc::c_short;
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &mut lock) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EAGAIN | libc::EACCES) => Ok(false),
        _ => Err(error),
    }
}

fn parent(pid: libc::pid_t) -> Option<libc::pid_t> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = text.rsplit_once(')')?;
    rest.split_whitespace().nth(1)?.parse().ok()
}

pub fn runs_us(holder: libc::pid_t) -> bool {
    let me = std::process::id().try_into().ok();
    let mut all = iter::successors(me, |pid| parent(*pid).filter(|up| *up > 0));
    all.any(|pid| pid == holder)
}

pub fn ours(lock: &libc::flock) -> bool {
    let held = lock.l_type != libc::F_UNLCK as libc::c_short;
    held && lock.l_pid > 0 && runs_us(lock.l_pid)
}

pub fn around(places: &Places) -> bool {
    let Ok(file) = File::open(places.apt_lock()) else {
        return false;
    };
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as libc::c_short;
    lock.l_whence = libc::SEEK_SET as libc::c_short;
    let asked = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut lock) } == 0;
    asked && ours(&lock)
}

pub fn shut_out(places: &Places, held: Option<&File>) -> bool {
    held.is_some() || around(places)
}

fn holder(places: &Places) -> String {
    let holder = Run::new().root(&places.root()).holder();
    holder.map_or_else(|| "apt".to_string(), |holder| holder.to_string())
}

pub fn lock(places: &Places, wait: Duration, says: &mut dyn FnMut(&str)) -> Result<File, String> {
    let place = places.apt_lock();
    let failed = |error: io::Error| t("Can't lock %s: %s", &[&place.display(), &error]);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o640)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(&place)
        .map_err(failed)?;
    let started = Instant::now();
    let mut waiting = None;
    while !take(&file).map_err(failed)? {
        let who = waiting.get_or_insert_with(|| {
            let who = holder(places);
            let words = "Waiting up to %d seconds for %s to finish";
            says(&t(words, &[&wait.as_secs(), &who]));
            who
        });
        if started.elapsed() >= wait {
            let words = "%s went on for %d seconds, so nothing changed: try again once it ends";
            return Err(t(words, &[who, &wait.as_secs()]));
        }
        thread::sleep(PAUSE);
    }
    Ok(file)
}
