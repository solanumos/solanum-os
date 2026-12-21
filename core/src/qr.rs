use qrcode::{Color, EcLevel, QrCode};

const QUIET: usize = 2;

struct Code {
    dark: Vec<bool>,
    width: usize,
}

impl Code {
    fn light(&self, x: usize, y: usize) -> bool {
        let inside = |at: usize| (QUIET..QUIET + self.width).contains(&at);
        !(inside(x) && inside(y) && self.dark[(y - QUIET) * self.width + x - QUIET])
    }

    fn halves(&self) -> Vec<String> {
        let size = self.width + 2 * QUIET;
        let half =
            |x: usize, y: usize| match (self.light(x, y), y + 1 < size && self.light(x, y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            };
        (0..size)
            .step_by(2)
            .map(|y| (0..size).map(|x| half(x, y)).collect())
            .collect()
    }

    fn blocks(&self) -> Vec<String> {
        let size = self.width + 2 * QUIET;
        let block = |x: usize, y: usize| if self.light(x, y) { "██" } else { "  " };
        (0..size)
            .map(|y| (0..size).map(|x| block(x, y)).collect())
            .collect()
    }
}

pub fn lines(text: &str, console: bool) -> Option<Vec<String>> {
    let code = QrCode::with_error_correction_level(text, EcLevel::L).ok()?;
    let width = code.width();
    let dark = code
        .to_colors()
        .into_iter()
        .map(|color| color == Color::Dark)
        .collect();
    let code = Code { dark, width };
    Some(match console {
        true => code.blocks(),
        false => code.halves(),
    })
}
