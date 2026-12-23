use os_core::burst::{self, Rows, SIDE};

pub fn logo() -> Rows {
    let frames = burst::frames();
    let mark = frames.iter().find(|frame| frame.mark);
    mark.map_or([0; SIDE], |frame| frame.rows)
}
