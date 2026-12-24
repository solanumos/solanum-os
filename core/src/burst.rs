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

fn failed(error: png::EncodingError) -> String {
    error.to_string()
}

fn bits(frames: &[Frame], scale: usize) -> Vec<u8> {
    let width = SIDE * frames.len() * scale;
    let mut bits = Vec::with_capacity(width / 8 * SIDE * scale);
    for y in 0..SIDE {
        let mut row = vec![0; width / 8];
        for at in 0..width {
            let x = at / scale;
            if lit(&frames[x / SIDE].rows, x % SIDE, y) {
                row[at / 8] |= 0x80 >> (at % 8);
            }
        }
        bits.extend(row.repeat(scale));
    }
    bits
}

pub fn strip(scale: usize, colour: Colour) -> Result<Vec<u8>, String> {
    let frames = frames();
    let (width, height) = (SIDE * frames.len() * scale, SIDE * scale);
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, width as u32, height as u32);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::One);
    encoder.set_palette(vec![0, 0, 0, colour.r, colour.g, colour.b]);
    encoder.set_trns(vec![0, 255]);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer
        .write_image_data(&bits(&frames, scale))
        .map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(data)
}

fn picture(
    side: usize,
    colour: Colour,
    on: impl Fn(usize, usize) -> bool,
) -> Result<Vec<u8>, String> {
    let mut pixels = Vec::with_capacity(side * side * 4);
    for at in 0..side * side {
        let alpha = if on(at % side, at / side) { 255 } else { 0 };
        pixels.extend([colour.r, colour.g, colour.b, alpha]);
    }
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, side as u32, side as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&pixels).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(data)
}

pub fn still(scale: usize, colour: Colour) -> Result<Vec<u8>, String> {
    let frames = frames();
    let rows = frames.iter().find(|frame| frame.mark);
    let rows = rows.map_or([0; SIDE], |frame| frame.rows);
    picture(SIDE * scale, colour, |x, y| {
        lit(&rows, x / scale, y / scale)
    })
}

pub fn square(side: usize, colour: Colour) -> Result<Vec<u8>, String> {
    picture(side, colour, |_, _| true)
}

pub fn clear(side: usize) -> Result<Vec<u8>, String> {
    picture(side, Colour::BLACK, |_, _| false)
}
