use std::collections::BTreeSet;
use std::fs::{self, DirBuilder, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, chown};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use solanum_common::events::{Event, Kind};
use solanum_common::fs as files;
use solanum_common::run::Output;
use solanum_common::words::t;

use crate::answers::Wishes;
use crate::bootimage;
use crate::commands::{Command, Gone, TARGET};
use crate::disks;
use crate::hands::{Erase, Hands};
use crate::holds::{Holds, mount_points};
use crate::layout::{Ids, partition};
use crate::live;
use crate::log;
use crate::report::{Seen, missing};
use crate::stream;

pub const PROGRAMS: &str = "/usr/sbin:/usr/bin:/sbin:/bin";
const MOUNTS: &str = "/proc/self/mountinfo";
const BLOCKS: &str = "/sys/class/block";
const MODULES: &str = "/usr/lib/modules";
const READERS: &str = "adm";
const ROOM: u64 = 16 << 20;
const USUAL: Duration = Duration::from_secs(30 * 60);
const LONG: Duration = Duration::from_secs(2 * 60 * 60);
const SLOW: [&str; 4] = ["sha256sum", "unsquashfs", "apt-get", "dracut"];

static BREAKS: Mutex<Breaks> = Mutex::new(Breaks {
    undo: Vec::new(),
    erase: Erase::No,
});

struct Breaks {
    undo: Vec<Command>,
    erase: Erase,
}

#[derive(Default)]
pub struct Here {
    pinned: Option<File>,
}

pub fn group(table: &str, name: &str) -> Option<u32> {
    table.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next()? == name).then_some(())?;
        fields.nth(1)?.parse().ok()
    })
}

fn failed<'a>(what: &'a str, path: &'a Path) -> impl Fn(io::Error) -> String + 'a {
    move |error| t(what, &[&path.display(), &error])
}

fn folder(path: &Path, mode: u32) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o755).create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

pub fn copy(from: &Path, to: &Path, readers: Option<u32>) -> io::Result<()> {
    folder(to, 0o750)?;
    chown(to, None, readers)?;
    for (name, path) in log::files(from)? {
        let place = to.join(name);
        files::install(&place, &fs::read(path)?, 0o640)?;
        chown(&place, None, readers)?;
    }
    Ok(())
}

pub fn remove(folder: &Path, start: &str) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let named = entry.file_name().to_string_lossy().starts_with(start);
        if named && !entry.file_type()?.is_dir() {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

fn breaks() -> MutexGuard<'static, Breaks> {
    BREAKS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn gone(command: &Command) -> bool {
    match &command.fine_once_gone {
        Some(Gone::Mount(place)) => !Here::default().mounted(place),
        Some(Gone::Device(device)) => !Here::default().there(device),
        None => false,
    }
}

fn not_undone(command: &Command) -> Option<String> {
    if gone(command) {
        return None;
    }
    let done = Here::default().run(command, None, &mut |_| {});
    if done.is_ok_and(|output| output.ok()) || gone(command) {
        return None;
    }
    if let Some(other) = &command.otherwise {
        return not_undone(&other.run);
    }
    let words = "%s failed, so what it closes may still be open";
    let why = command.may_fail.clone();
    Some(why.unwrap_or_else(|| t(words, &[command])))
}

pub fn clean_up() -> Vec<String> {
    let undo = std::mem::take(&mut breaks().undo);
    stream::end_running();
    undo.iter().rev().filter_map(not_undone).collect()
}

pub fn broken() -> Vec<Event> {
    let (open, erase) = {
        let breaks = breaks();
        (!breaks.undo.is_empty(), breaks.erase)
    };
    let words = match erase {
        Erase::No => "The installer itself broke. Nothing on the disk was erased",
        Erase::Begun => "The installer itself broke. What was on the disk may be gone",
        Erase::Done => {
            "The installer itself broke. The disk was erased, and the install on it isn't finished"
        }
    };
    let mut events = vec![Event::new(Kind::Fail, &t(words, &[]))];
    let left = clean_up();
    if open && left.is_empty() {
        let closed = "What it had mounted and opened is closed again";
        events.push(Event::new(Kind::Text, &t(closed, &[])));
    }
    events.extend(left.iter().map(|why| Event::new(Kind::Warn, why)));
    events
}

impl Hands for Here {
    fn look(&mut self, wishes: &Wishes) -> Result<Seen, String> {
        Seen::read(wishes)
    }

    fn ids(&mut self) -> Result<Ids, String> {
        Ids::fresh()
    }

    fn missing(&mut self, programs: &BTreeSet<String>) -> Vec<String> {
        missing(programs, PROGRAMS)
    }

    fn pin(&mut self, device: &str) -> io::Result<()> {
        self.pinned = Some(File::open(device)?);
        Ok(())
    }

    fn free(&mut self, device: &str) -> io::Result<()> {
        disks::free(device)
    }

    fn mounted(&mut self, place: &str) -> bool {
        let mounts = fs::read_to_string(MOUNTS).map(|text| mount_points(&text));
        mounts.map_or(true, |mounts| mounts.iter().any(|mount| mount == place))
    }

    fn holds(&mut self) -> Holds {
        Holds::read()
    }

    fn there(&mut self, device: &str) -> bool {
        Path::new(device).symlink_metadata().is_ok()
    }

    fn stick_gone(&mut self) -> bool {
        live::gone()
    }

    fn run(
        &mut self,
        command: &Command,
        input: Option<Vec<u8>>,
        heard: &mut dyn FnMut(&str),
    ) -> Result<Output, String> {
        let limit = match SLOW.contains(&command.runs()) {
            true => LONG,
            false => USUAL,
        };
        stream::run(&command.program, &command.args, input, limit, heard)
            .map_err(|error| t("Can't start %s: %s", &[&command.program, &error]))
    }

    fn read(&mut self, path: &str) -> Result<String, String> {
        let path = Path::new(path);
        match files::read_text(path, ROOM) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
            read => read.map_err(failed("Can't read %s: %s", path)),
        }
    }

    fn write(&mut self, path: &str, text: &str, mode: u32) -> Result<(), String> {
        let path = Path::new(path);
        files::install(path, text.as_bytes(), mode).map_err(failed("Can't write %s: %s", path))
    }

    fn link(&mut self, path: &str, to: &str) -> Result<(), String> {
        let path = Path::new(path);
        files::link(Path::new(to), path).map_err(failed("Can't write %s: %s", path))
    }

    fn remove(&mut self, folder: &str, start: &str) -> Result<(), String> {
        let folder = Path::new(folder);
        remove(folder, start).map_err(failed("Can't take files out of %s: %s", folder))
    }

    fn modules(&mut self, release: &str, root: &str) -> Result<Vec<String>, String> {
        let link = partition(root);
        let link = Path::new(&link);
        let device = fs::canonicalize(link).map_err(failed("Can't find %s: %s", link))?;
        let disk = Path::new(BLOCKS).join(device.file_name().unwrap_or_default());
        let modules = format!("{TARGET}{MODULES}");
        let names = [bootimage::CRYPT, "btrfs"];
        bootimage::wanted(Path::new(&modules), release, &names, &disk)
    }

    fn if_it_breaks(&mut self, undo: &[Command], erase: Erase) {
        *breaks() = Breaks {
            undo: undo.to_vec(),
            erase,
        };
    }

    fn keep(&mut self, from: &Path, folder: &str) -> Result<(), String> {
        let table = fs::read_to_string(format!("{TARGET}/etc/group")).unwrap_or_default();
        let folder = Path::new(folder);
        copy(from, folder, group(&table, READERS)).map_err(failed("Can't write %s: %s", folder))
    }
}
