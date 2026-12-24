use std::thread;
use std::time::{Duration, Instant};

use solanum_common::lock::{self, Busy, Held};
use solanum_common::words::t;

const INSTALL: &str = "os-install";
const LONGEST: Duration = Duration::from_secs(90);
const TICK: Duration = Duration::from_millis(200);

pub fn waited<T>(
    longest: Duration,
    tick: Duration,
    mut take: impl FnMut() -> Result<T, Busy>,
) -> Result<T, Busy> {
    let end = Instant::now() + longest;
    loop {
        match take() {
            Err(Busy::Held(_)) if Instant::now() < end => thread::sleep(tick),
            ended => return ended,
        }
    }
}

pub fn words(busy: Busy) -> String {
    let own = "An install from before still ends its last step, which can take some minutes. Try again then";
    match busy {
        Busy::Held(holder) if holder.name == INSTALL => t(own, &[]),
        busy => busy.to_string(),
    }
}

pub fn mine(name: &str) -> Result<Held, String> {
    waited(LONGEST, TICK, || lock::changing(name)).map_err(words)
}
