use std::fs;
use std::io;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use os_core::desk;
use os_core::kept::{self, Kept};
use os_core::session::{Ends, Place, SWAY, SWAY_CONFIG, TEXT, Way, keyboard};
use solanum_common::log;

const PAUSE: Duration = Duration::from_secs(1);
const LATE_KEYBOARDS: (&str, &str) = ("WLR_LIBINPUT_NO_DEVICES", "1");
const ENDED: &str = "window-ended";

fn window() -> Command {
    let kept = kept::place().and_then(|path| Kept::read(&path));
    let wishes = kept.map_or_else(desk::wishes_here, |kept| kept.wishes);
    let mut command = Command::new(SWAY);
    command.args(["--config", SWAY_CONFIG]);
    command.envs(keyboard(&wishes.keyboard));
    command.env(LATE_KEYBOARDS.0, LATE_KEYBOARDS.1);
    command
}

fn run(way: Way) -> io::Result<Option<i32>> {
    if way == Way::Text {
        return Ok(Command::new(TEXT).status()?.code());
    }
    let ended = kept::place().map(|path| path.with_file_name(ENDED));
    let ended = ended.unwrap_or_default();
    let _ = fs::remove_file(&ended);
    window().status()?;
    let code = fs::read_to_string(&ended).unwrap_or_default();
    Ok(code.trim().parse().ok())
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
            Ok(code) => {
                log::info(format_args!("{way:?} ended: {code:?}"));
                code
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
