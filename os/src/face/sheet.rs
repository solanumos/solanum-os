use ratatui::text::{Line, Span};
use solanum_common::words::t;

use super::screen::Drawn;
use super::text::{dim, flip, pad};

const WIDE: usize = 72;
const TALL: usize = 26;
const ROOMY: usize = 28;
const COLUMNS: usize = 80;
const ROWS: usize = 24;
const GUTTER: usize = 2;
const HEAD: usize = 2;

#[derive(Clone, Copy, Debug)]
pub struct Sheet {
    pub width: usize,
    left: usize,
    top: usize,
    rows: usize,
}

#[derive(Default)]
pub struct Body {
    pub lines: Vec<Line<'static>>,
    pub first: usize,
    pub last: usize,
    pub cursor: Option<usize>,
}

impl Sheet {
    pub fn on((columns, rows): (usize, usize)) -> Sheet {
        Sheet::within((columns, rows), WIDE)
    }

    pub fn whole((columns, rows): (usize, usize)) -> Sheet {
        let sheet = Sheet::within((columns, rows), columns);
        Sheet {
            top: sheet.top.min(1),
            ..sheet
        }
    }

    fn within((columns, rows): (usize, usize), most: usize) -> Sheet {
        let margin = match columns {
            COLUMNS.. => 2 * GUTTER,
            _ => GUTTER,
        };
        let width = columns.saturating_sub(2 * margin).clamp(1, most.max(1));
        Sheet {
            width,
            left: (columns.saturating_sub(width) / 2).max(GUTTER),
            top: match rows {
                ROOMY.. => (rows - TALL) / 2,
                ROWS.. => 1,
                _ => 0,
            },
            rows,
        }
    }

    fn before(&self) -> String {
        " ".repeat(self.left - GUTTER)
    }

    pub fn line(&self, sign: &str, words: Vec<Span<'static>>) -> Line<'static> {
        let start = format!("{}{}", self.before(), pad(sign, GUTTER));
        let mut spans = vec![Span::raw(start)];
        spans.extend(words);
        Line::from(spans)
    }

    pub fn slab(&self, words: &str) -> Line<'static> {
        let words = pad(&format!("  {words}"), self.width + 2 * GUTTER);
        Line::from(vec![Span::raw(self.before()), flip(words)])
    }

    fn floor(&self) -> usize {
        self.rows - usize::from(self.rows >= ROOMY)
    }

    fn between(&self, floor: usize, foot: usize) -> usize {
        floor.saturating_sub(self.top + HEAD + 1 + foot).max(1)
    }

    pub fn room(&self, foot: usize) -> usize {
        self.between(self.floor(), foot)
    }

    fn least(&self, foot: usize) -> usize {
        let sheet = self.top + TALL;
        self.between(sheet.min(self.floor()), foot)
    }

    fn more(&self, arrow: &str, count: usize) -> Line<'static> {
        match count {
            0 => Line::default(),
            1 => self.line("", vec![dim(t("%s 1 more line", &[&arrow]))]),
            _ => self.line("", vec![dim(t("%s %d more lines", &[&arrow, &count]))]),
        }
    }

    pub fn drawn(
        &self,
        head: Line<'static>,
        body: Body,
        foot: Vec<Line<'static>>,
        skipped: usize,
    ) -> Drawn {
        let room = self.room(foot.len());
        let all = body.lines.len();
        let below = all.saturating_sub(skipped + room);
        let mut lines = vec![Line::default(); self.top];
        lines.extend([head, self.more("↑", skipped)]);
        let start = lines.len();
        lines.extend(body.lines.into_iter().skip(skipped).take(room));
        lines.resize(
            start + all.clamp(self.least(foot.len()), room),
            Line::default(),
        );
        lines.push(self.more("↓", below));
        lines.extend(foot);
        lines.resize(self.rows, Line::default());
        let seen = (skipped..skipped + room).contains(&body.first);
        let sign = self.left - GUTTER;
        let column = body.cursor.map_or(sign, |cursor| self.left + cursor);
        let cursor = match seen {
            true => (column, start + body.first - skipped),
            false => (sign, start),
        };
        Drawn { lines, cursor }
    }
}
