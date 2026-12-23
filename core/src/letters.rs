use std::collections::BTreeMap;

const PIXELS: &str = include_str!("letters.txt");
const WIDE: usize = 7;
const HIGH: usize = 14;
const START: &[u8] = b"FILE\0\0\0\x04PFF2";
const WEIGHT: f64 = 0.87;

pub struct Tones {
    pub width: usize,
    pub height: usize,
    tones: Vec<u8>,
}

struct Glyph {
    width: usize,
    height: usize,
    left: i32,
    bottom: i32,
    step: i32,
    bits: Vec<u8>,
}

pub struct Face {
    glyphs: BTreeMap<u32, Glyph>,
}

impl Tones {
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.tones[y * self.width + x]
    }

    pub fn row(&self, y: usize) -> &[u8] {
        &self.tones[y * self.width..(y + 1) * self.width]
    }
}

fn cell(letter: char) -> Option<u128> {
    if letter == ' ' {
        return Some(0);
    }
    let rows = |line: &str| Some(line.strip_prefix(letter)?.strip_prefix(' ')?.to_string());
    u128::from_str_radix(&PIXELS.lines().find_map(rows)?, 16).ok()
}

pub fn pixels(text: &str, scale: usize) -> Option<Tones> {
    let cells: Vec<u128> = text.chars().map(cell).collect::<Option<_>>()?;
    let mut tones = Vec::new();
    for y in 0..HIGH {
        let mut row = Vec::new();
        for cell in &cells {
            let bits = cell >> (8 * (HIGH - 1 - y));
            for x in (0..WIDE).rev() {
                let tone = if (bits >> x) & 1 == 1 { u8::MAX } else { 0 };
                row.extend([tone].repeat(scale));
            }
        }
        tones.extend(row.repeat(scale));
    }
    Some(Tones {
        width: cells.len() * WIDE * scale,
        height: HIGH * scale,
        tones,
    })
}

fn number(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at + 4)?.try_into().ok()?;
    usize::try_from(u32::from_be_bytes(bytes)).ok()
}

fn short(data: &[u8], at: usize) -> Option<i32> {
    let bytes = data.get(at..at + 2)?.try_into().ok()?;
    Some(i32::from(i16::from_be_bytes(bytes)))
}

impl Glyph {
    fn read(data: &[u8], at: usize) -> Option<Glyph> {
        let field = |place: usize| short(data, at + 2 * place);
        let (width, height) = (field(0)?.try_into().ok()?, field(1)?.try_into().ok()?);
        let size = usize::checked_mul(width, height)?.div_ceil(8);
        Some(Glyph {
            width,
            height,
            left: field(2)?,
            bottom: field(3)?,
            step: field(4)?,
            bits: data.get(at + 10..)?.get(..size)?.to_vec(),
        })
    }

    fn dots(&self) -> impl Iterator<Item = (i32, i32)> {
        let bytes = self.bits.iter().enumerate().filter(|(_, byte)| **byte > 0);
        let dots = bytes.flat_map(|(at, byte)| {
            let lit = (0..8).filter(move |bit| (byte >> (7 - bit)) & 1 == 1);
            lit.map(move |bit| at * 8 + bit)
        });
        dots.map(|at| ((at % self.width) as i32, (at / self.width) as i32))
    }
}

impl Face {
    pub fn read(data: &[u8]) -> Option<Face> {
        let mut at = data.starts_with(START).then_some(START.len())?;
        let index = loop {
            let size = number(data, at + 4)?;
            match data.get(at..at + 4)? {
                b"CHIX" => break data.get(at + 8..)?.get(..size)?,
                _ => at = at.checked_add(8)?.checked_add(size)?,
            }
        };
        let glyph = |entry: &[u8]| {
            let code = number(entry, 0)?;
            Some((code as u32, Glyph::read(data, number(entry, 5)?)?))
        };
        let glyphs = index.chunks_exact(9).map(glyph).collect::<Option<_>>()?;
        Some(Face { glyphs })
    }

    pub fn line(&self, text: &str, (above, below): (usize, usize), over: usize) -> Option<Tones> {
        let glyph = |letter: char| self.glyphs.get(&u32::from(letter));
        let glyphs: Vec<&Glyph> = text.chars().map(glyph).collect::<Option<_>>()?;
        let long: i32 = glyphs.iter().map(|glyph| glyph.step).sum();
        let (width, height) = (usize::try_from(long).ok()?.div_ceil(over), above + below);
        let (mut counts, mut pen) = (vec![0; width * height], 0);
        for glyph in glyphs {
            let top = (above * over) as i32 - glyph.bottom - glyph.height as i32;
            for (x, y) in glyph.dots() {
                let place = |at: i32| usize::try_from(at).ok().map(|at| at / over);
                let (x, y) = (place(pen + glyph.left + x), place(top + y));
                if let (Some(x), Some(y)) = (x.filter(|x| *x < width), y.filter(|y| *y < height)) {
                    counts[y * width + x] += 1;
                }
            }
            pen += glyph.step;
        }
        let tone = |count: usize| {
            let part = count as f64 / (over * over) as f64;
            (part.powf(WEIGHT) * f64::from(u8::MAX)).round() as u8
        };
        Some(Tones {
            width,
            height,
            tones: counts.into_iter().map(tone).collect(),
        })
    }
}
