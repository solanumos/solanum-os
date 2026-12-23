use os_core::burst::{self, Rows, SIDE};

fn drawn(lit: impl Fn(f64, f64) -> bool) -> Rows {
    std::array::from_fn(|y| {
        let on = (0..SIDE).filter(|x| lit(*x as f64, y as f64));
        on.fold(0, |row, x| row | 1 << (SIDE - 1 - x))
    })
}

fn within(at: f64, from: f64, to: f64) -> bool {
    (from..=to).contains(&at)
}

pub fn logo() -> Rows {
    let frames = burst::frames();
    let mark = frames.iter().find(|frame| frame.mark);
    mark.map_or([0; SIDE], |frame| frame.rows)
}

pub fn key() -> Rows {
    drawn(|x, y| {
        let ring = within((x - 8.5).hypot(y - 15.5), 4.2, 7.3);
        let shaft = within(x, 15.0, 30.0) && within(y, 14.0, 16.0);
        let short = within(x, 22.0, 24.0) && within(y, 17.0, 20.0);
        let long = within(x, 28.0, 30.0) && within(y, 17.0, 22.0);
        ring || shaft || short || long
    })
}
