use std::ffi::OsString;
use std::fs::{self, DirBuilder, File};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{DirBuilderExt, symlink};
use std::path::PathBuf;

use solanum_common::events::{self, Event, Hold, Kind};
use solanum_common::lock::{self, Busy, Held};
use solanum_common::run::{Limit, Output};
use solanum_common::words::t;

use crate::apt;
use crate::grub::UPDATE;
use crate::luks::{Command, Input};
use crate::places::Places;
use crate::tpm::CREDENTIAL;

pub const PINS: &str = "pin-";
const BUILDER: &str = "dracut";
const BUILD_TIME: u64 = 1800;
const GRUB_TIME: u64 = 600;
const TIME: u64 = 300;
const MOST: usize = 32 << 20;
const QUIET: [libc::c_int; 8] = [
    libc::SIGINT,
    libc::SIGTERM,
    libc::SIGHUP,
    libc::SIGQUIT,
    libc::SIGPIPE,
    libc::SIGTSTP,
    libc::SIGTTIN,
    libc::SIGTTOU,
];

pub trait Runs {
    fn begin(&mut self) -> Result<(), String>;

    fn idle(&mut self) -> Result<(), String>;

    fn without_apt(&mut self) -> Result<(), String>;

    fn run(&mut self, command: &Command, secrets: &[&str]) -> Result<Output, String>;

    fn enrol(&mut self, command: &Command, secret: &str, pin: &str) -> Result<Output, String>;
}

pub trait Talks {
    fn secret(&mut self, question: &str) -> Option<String>;

    fn typed(&mut self, question: &str) -> Option<String>;

    fn say(&mut self, kind: Kind, text: &str);
}

#[derive(Default)]
pub struct Here {
    places: Places,
    says: Option<fn(&str)>,
    held: Option<(Held, Hold)>,
    apt: Option<File>,
}

struct Credentials {
    folder: PathBuf,
    _pin: File,
}

fn limit(command: &Command, secrets: &[&str]) -> Result<Limit, String> {
    let input = command.fed(secrets)?;
    let time = match command.program {
        BUILDER => BUILD_TIME,
        UPDATE => GRUB_TIME,
        _ => TIME,
    };
    let limit = Limit::secs(time).most(MOST);
    let limit = match command.program {
        UPDATE => limit,
        _ => limit.english(),
    };
    Ok(match command.input {
        Input::Nothing => limit,
        _ => limit.feed(input),
    })
}

fn ran(command: &Command, limit: &Limit) -> Result<Output, String> {
    limit
        .capture(command.program, &command.args)
        .map_err(|error| t("Can't start %s: %s", &[&command.program, &error]))
}

fn in_memory(data: &[u8]) -> io::Result<File> {
    let fd = unsafe { libc::memfd_create(c"solanum-pin".as_ptr(), 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(data)?;
    Ok(file)
}

impl Credentials {
    fn new(places: &Places, pin: &str) -> io::Result<Credentials> {
        let file = in_memory(pin.as_bytes())?;
        let folder = places.aside().join(format!("{PINS}{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&folder)?;
        let made = Credentials { folder, _pin: file };
        let place = format!("/proc/self/fd/{}", made._pin.as_raw_fd());
        symlink(place, made.folder.join(CREDENTIAL))?;
        Ok(made)
    }
}

impl Drop for Credentials {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.folder.join(CREDENTIAL));
        let _ = fs::remove_dir(&self.folder);
    }
}

impl Here {
    pub fn under(places: Places) -> Here {
        Here {
            places,
            ..Here::default()
        }
    }

    pub fn saying(self, says: fn(&str)) -> Here {
        Here {
            says: Some(says),
            ..self
        }
    }
}

fn sent(words: &str) {
    events::send(&Event::new(Kind::Busy, words));
}

fn busy(busy: Busy) -> String {
    match busy {
        Busy::Held(holder) => {
            let words = "%s is changing the system. Try again once it's done";
            t(words, &[&holder])
        }
        busy => busy.to_string(),
    }
}

impl Runs for Here {
    fn begin(&mut self) -> Result<(), String> {
        if self.held.is_some() {
            return Ok(());
        }
        let held = lock::changing("solanum-os").map_err(busy)?;
        for signal in QUIET {
            unsafe { libc::signal(signal, libc::SIG_IGN) };
        }
        self.held = Some((held, events::hold()));
        Ok(())
    }

    fn idle(&mut self) -> Result<(), String> {
        let holder = lock::holder().filter(|_| self.held.is_none());
        holder.map_or(Ok(()), |holder| Err(busy(Busy::Held(holder))))
    }

    fn without_apt(&mut self) -> Result<(), String> {
        if apt::shut_out(&self.places, self.apt.as_ref()) {
            return Ok(());
        }
        self.begin()?;
        let mut says = self.says.unwrap_or(sent);
        self.apt = Some(apt::lock(&self.places, apt::WAIT, &mut says)?);
        Ok(())
    }

    fn run(&mut self, command: &Command, secrets: &[&str]) -> Result<Output, String> {
        ran(command, &limit(command, secrets)?)
    }

    fn enrol(&mut self, command: &Command, secret: &str, pin: &str) -> Result<Output, String> {
        let credentials = Credentials::new(&self.places, pin)
            .map_err(|error| t("The PIN can't be handed over: %s", &[&error]))?;
        let folder = OsString::from(&credentials.folder);
        let limit = limit(command, &[secret])?.env("CREDENTIALS_DIRECTORY", folder);
        ran(command, &limit)
    }
}
