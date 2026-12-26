use crate::letters::{self, Face, Tones};
use crate::paint::Colours;

const ROW: usize = 28;
const LINE: (usize, usize) = (16, 6);
const PAD: usize = 8;
const DOT: usize = 8;
const DOTS: usize = 20;
const WIDE: usize = 352;
const HIGH: usize = 50;
const EDGE: usize = 2;
const SHADES: u8 = 64;
pub const FACE: usize = 128;
const BODY: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Heading,
    Quiet,
    Loud,
    Label,
}

use Style::{Heading, Label, Loud, Quiet};

pub const WORDS: [(Style, &str); 14] = [
    (Heading, "Disk password"),
    (Heading, "Recovery key"),
    (Heading, "PIN"),
    (Heading, "Password"),
    (Quiet, "Type it, then press Enter"),
    (Quiet, "Or the recovery key, then press Enter"),
    (Quiet, "Checking…"),
    (Loud, "That isn't the disk password"),
    (Loud, "That isn't the PIN"),
    (Loud, "The PIN didn't open the disk"),
    (Label, "CAPS LOCK"),
    (Heading, "Password or recovery key"),
    (Loud, "That password or key isn't right"),
    (Loud, "That isn't the recovery key"),
];

#[derive(Clone, Copy)]
enum Ink {
    Plain,
    Quiet,
    Turned,
}

struct Sheet {
    width: usize,
    pixels: Vec<u8>,
}

fn mixed(under: u8, over: u8, shade: u8) -> u8 {
    let (share, all) = (u32::from(shade), u32::from(SHADES - 1));
    ((u32::from(under) * (all - share) + u32::from(over) * share + all / 2) / all) as u8
}

fn palette(colours: &Colours) -> Vec<u8> {
    let (ground, ink) = (colours.background, colours.foreground);
    let mut palette = Vec::new();
    for (under, over) in [(ground, ink), (ground, colours.muted), (ink, ground)] {
        for shade in 0..SHADES {
            let channel = |under, over| mixed(under, over, shade);
            palette.extend([
                channel(under.r, over.r),
                channel(under.g, over.g),
                channel(under.b, over.b),
            ]);
        }
    }
    palette
}

impl Ink {
    fn shade(self, tone: u8) -> u8 {
        let shade = u32::from(tone) * u32::from(SHADES - 1) + u32::from(u8::MAX / 2);
        self as u8 * SHADES + (shade / u32::from(u8::MAX)) as u8
    }
}

impl Sheet {
    fn new(width: usize, height: usize) -> Sheet {
        Sheet {
            width,
            pixels: vec![Ink::Plain.shade(0); width * height],
        }
    }

    fn row(&mut self, left: usize, y: usize, wide: usize) -> &mut [u8] {
        let at = y * self.width + left;
        &mut self.pixels[at..at + wide]
    }

    fn fill(&mut self, (left, top): (usize, usize), (wide, high): (usize, usize), shade: u8) {
        for y in top..top + high {
            self.row(left, y, wide).fill(shade);
        }
    }

    fn words(&mut self, top: usize, tones: &Tones, pad: usize, ink: Ink) {
        let (left, wide) = ((self.width - tones.width) / 2, tones.width);
        self.fill(
            (left - pad, top),
            (wide + 2 * pad, tones.height),
            ink.shade(0),
        );
        for y in 0..tones.height {
            for (pixel, tone) in self.row(left, top + y, wide).iter_mut().zip(tones.row(y)) {
                *pixel = ink.shade(*tone);
            }
        }
    }

    fn png(&self, colours: &Colours) -> Result<Vec<u8>, String> {
        let failed = |error: png::EncodingError| error.to_string();
        let mut data = Vec::new();
        let height = self.pixels.len() / self.width;
        let mut encoder = png::Encoder::new(&mut data, self.width as u32, height as u32);
        encoder.set_color(png::ColorType::Indexed);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_palette(palette(colours));
        let mut writer = encoder.write_header().map_err(failed)?;
        writer.write_image_data(&self.pixels).map_err(failed)?;
        writer.finish().map_err(failed)?;
        Ok(data)
    }
}

fn body(face: Option<&Face>, text: &str, scale: usize) -> Option<Tones> {
    let line = (LINE.0 * scale, LINE.1 * scale);
    let drawn = face.and_then(|face| face.line(text, line, FACE / BODY / scale));
    let fits = |tones: &Tones| tones.width <= (WIDE - 2 * PAD) * scale;
    let drawn = drawn.filter(fits);
    drawn.or_else(|| letters::pixels(&text.replace('…', "..."), scale))
}

pub fn sheet(scale: usize, colours: &Colours, face: Option<&Face>) -> Result<Vec<u8>, String> {
    let row = ROW * scale;
    let mut sheet = Sheet::new(WIDE * scale, (WORDS.len() + 3) * row);
    for (at, (style, text)) in WORDS.iter().enumerate() {
        let tones = match style {
            Heading => letters::pixels(text, 2 * scale),
            Label => letters::pixels(text, scale),
            Quiet | Loud => body(face, text, scale),
        };
        let (pad, ink) = match style {
            Heading => (0, Ink::Plain),
            Quiet => (0, Ink::Quiet),
            Loud | Label => (PAD * scale, Ink::Turned),
        };
        if let Some(tones) = tones {
            sheet.words(at * row, &tones, pad, ink);
        }
    }
    let (ground, lit) = (Ink::Plain.shade(0), Ink::Plain.shade(u8::MAX));
    let (dot, edge) = (DOT * scale, EDGE * scale);
    for at in 0..DOTS {
        sheet.fill((2 * at * dot, WORDS.len() * row), (dot, dot), lit);
    }
    let (top, wide, high) = ((WORDS.len() + 1) * row, WIDE * scale, HIGH * scale);
    sheet.fill((0, top), (wide, high), lit);
    let inside = (wide - 2 * edge, high - 2 * edge);
    sheet.fill((edge, top + edge), inside, ground);
    sheet.png(colours)
}
