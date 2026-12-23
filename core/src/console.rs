use std::fs;

use solanum_common::run::Limit;

const SCREEN: &str = "/sys/class/graphics/fb0/virtual_size";
const LETTERS: [(usize, usize); 6] = [(16, 32), (14, 28), (12, 24), (11, 22), (10, 20), (10, 18)];
const LEAST: (usize, usize) = (100, 39);
const USUAL: &str = "Uni2-Fixed16";
const LOADER: &str = "setfont";
const LONGEST: u64 = 10;

pub fn size(text: &str) -> Option<(usize, usize)> {
    let (width, height) = text.trim().split_once(',')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}

pub fn letters((width, height): (usize, usize)) -> Option<String> {
    let fits = |(wide, high): &(usize, usize)| width / wide >= LEAST.0 && height / high >= LEAST.1;
    let (wide, high) = LETTERS.into_iter().find(fits)?;
    Some(format!("Uni2-Terminus{high}x{wide}"))
}

fn load(name: &str) -> bool {
    let output = Limit::secs(LONGEST).capture(LOADER, &[name]);
    output.is_ok_and(|output| output.ok())
}

pub fn screen() -> String {
    fs::read_to_string(SCREEN).unwrap_or_default()
}

pub fn enlarge(screen: &str, fits: impl Fn() -> bool) {
    let Some(name) = size(screen).and_then(letters) else {
        return;
    };
    if load(&name) && !fits() {
        load(USUAL);
    }
}
