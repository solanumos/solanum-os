use std::thread;

use solanum_common::log;

pub fn aside(work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().spawn(work) {
        log::warn(format_args!("a thread didn't start: {error}"));
    }
}
