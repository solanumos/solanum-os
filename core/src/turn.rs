use std::thread;
use std::time::{Duration, Instant};

use solanum_common::lock::{self, Busy, Held};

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

pub fn mine(name: &str) -> Result<Held, String> {
    waited(LONGEST, TICK, || lock::changing(name)).map_err(|busy| busy.to_string())
}
