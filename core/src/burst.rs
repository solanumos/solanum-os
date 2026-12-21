use solanum_common::theme::Colour;

pub const SIDE: usize = 32;
const FLIPBOOK: &str = include_str!("flipbook.txt");
const MARK: &str = "logo6";

pub type Rows = [u32; SIDE];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub ticks: u32,
    pub mark: bool,
    pub rows: Rows,
}

fn frame(line: &str) -> Option<Frame> {
    let mut words = line.split(' ');
    let ticks = words.next()?.parse().ok()?;
    let mark = words.next()? == MARK;
    let rows: Option<Vec<u32>> = words
        .map(|word| u32::from_str_radix(word, 16).ok())
        .collect();
    let rows = rows?.try_into().ok()?;
    Some(Frame { ticks, mark, rows })
}

pub fn frames() -> Vec<Frame> {
    FLIPBOOK.lines().filter_map(frame).collect()
}

fn lit(rows: &Rows, x: usize, y: usize) -> bool {
    (rows[y] >> (SIDE - 1 - x)) & 1 == 1
}

fn picture(
    width: usize,
    height: usize,
    colour: Colour,
    on: impl Fn(usize, usize) -> bool,
) -> Result<Vec<u8>, String> {
    let failed = |error: png::EncodingError| error.to_string();
    let mut pixels = Vec::with_capacity(width * height * 4);
    for at in 0..width * height {
        let alpha = if on(at % width, at / width) { 255 } else { 0 };
        pixels.extend([colour.r, colour.g, colour.b, alpha]);
    }
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&pixels).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(data)
}

pub fn strip(scale: usize, colour: Colour) -> Result<Vec<u8>, String> {
    let frames = frames();
    let side = SIDE * scale;
    picture(side * frames.len(), side, colour, |x, y| {
        lit(&frames[x / side].rows, x % side / scale, y / scale)
    })
}

pub fn still(scale: usize, colour: Colour) -> Result<Vec<u8>, String> {
    let frames = frames();
    let rows = frames.iter().find(|frame| frame.mark);
    let rows = rows.map_or([0; SIDE], |frame| frame.rows);
    let side = SIDE * scale;
    picture(side, side, colour, |x, y| lit(&rows, x / scale, y / scale))
}

pub fn square(side: usize, colour: Colour) -> Result<Vec<u8>, String> {
    picture(side, side, colour, |_, _| true)
}
