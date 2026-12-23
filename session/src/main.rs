use std::io;
use std::process::{Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use os_core::desk;
use os_core::kept::{self, Kept};
use os_core::session::{CAGE, Ends, Place, TEXT, WINDOW, Way, keyboard};
use solanum_common::log;

const PAUSE: Duration = Duration::from_secs(1);
const LATE_KEYBOARDS: (&str, &str) = ("WLR_LIBINPUT_NO_DEVICES", "1");

fn window() -> Command {
    let kept = kept::place().and_then(|path| Kept::read(&path));
    let wishes = kept.map_or_else(desk::wishes_here, |kept| kept.wishes);
    let mut command = Command::new(CAGE);
    command.args(["-d", "-s", "--", WINDOW]);
    command.envs(keyboard(&wishes.keyboard));
    command.env(LATE_KEYBOARDS.0, LATE_KEYBOARDS.1);
    command
}

fn run(way: Way) -> io::Result<ExitStatus> {
    match way {
        Way::Window => window().status(),
        Way::Text => Command::new(TEXT).status(),
    }
}

fn main() {
    log::start("installer-session");
    let started = Instant::now();
    let mut ends = Ends::default();
    let mut way = Place::read().first();
    loop {
        log::info(format_args!("the installer starts as {way:?}"));
        let began = Instant::now();
        let code = match run(way) {
            Ok(status) => {
                log::info(format_args!("{way:?} ended: {status}"));
                status.code()
            }
            Err(error) => {
                log::error(format_args!("{way:?} can't start: {error}"));
                None
            }
        };
        way = ends.next(way, started.elapsed(), began.elapsed(), code);
        thread::sleep(PAUSE);
    }
}
