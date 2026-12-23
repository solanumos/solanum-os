use std::fs;
use std::path::PathBuf;

use solanum_common::{fs as files, log, paths};

const MARK: &str = "welcome-seen";

fn mark() -> PathBuf {
    paths::state().join(MARK)
}

pub fn already() -> bool {
    mark().exists()
}

pub fn now() {
    let done = fs::create_dir_all(paths::state()).and_then(|()| files::write(&mark(), b""));
    if let Err(error) = done {
        log::warn(format_args!(
            "{}: {error}; the welcome opens again at the next login",
            mark().display()
        ));
    }
}
