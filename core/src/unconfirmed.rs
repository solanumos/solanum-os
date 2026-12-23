use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use crate::places::Places;

const MARK: &str = "recovery-key-unconfirmed";

fn mark(places: &Places) -> PathBuf {
    places.seen().join(MARK)
}

pub fn left(places: &Places) -> bool {
    fs::symlink_metadata(mark(places)).is_ok_and(|info| info.is_file() && info.uid() == 0)
}

pub fn clear(places: &Places) -> io::Result<()> {
    match fs::remove_file(mark(places)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
