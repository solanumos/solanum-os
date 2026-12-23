use std::io::{self, Stdout};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{self, Event, KeyEvent, KeyEventKind};
use crossterm::terminal;
use os_core::console as letters;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Position, Rect};
use ratatui::style::Modifier;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use ratatui::{Frame, Terminal};
use solanum_common::tui;

use super::text::console;

const GONE: libc::c_short = libc::POLLHUP | libc::POLLERR | libc::POLLNVAL;
const LEAST: (u16, u16) = (80, 24);
static ONE: u64 = 1;

#[derive(Clone)]
pub struct Bell(Arc<OwnedFd>);

pub struct Screen {
    terminal: Terminal<CrosstermBackend<Stdout>>,
    bell: Bell,
    _kit: tui::Screen,
}

#[derive(Default)]
pub struct Drawn {
    pub lines: Vec<Line<'static>>,
    pub cursor: (usize, usize),
}

fn polled(fd: RawFd) -> libc::pollfd {
    libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    }
}

impl Bell {
    pub fn new() -> io::Result<Bell> {
        let bell = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        match bell {
            ..0 => Err(io::Error::last_os_error()),
            bell => Ok(Bell(Arc::new(unsafe { OwnedFd::from_raw_fd(bell) }))),
        }
    }

    pub fn ring(&self) {
        let one = (&raw const ONE).cast();
        unsafe { libc::write(self.0.as_raw_fd(), one, size_of::<u64>()) };
    }

    fn hush(&self) {
        let mut rung = 0u64;
        let place = (&raw mut rung).cast();
        unsafe { libc::read(self.0.as_raw_fd(), place, size_of::<u64>()) };
    }
}

fn shade(tone: Modifier) -> Modifier {
    let loud = match tone.intersects(Modifier::DIM | Modifier::REVERSED) {
        true => Modifier::empty(),
        false => Modifier::BOLD,
    };
    tone.difference(Modifier::DIM | Modifier::BOLD) | loud
}

fn cleaned(frame: &mut Frame) {
    let console = console();
    for cell in &mut frame.buffer_mut().content {
        if cell.symbol().chars().any(char::is_control) {
            cell.set_symbol(" ");
        }
        if console && cell.symbol() != " " {
            cell.modifier = shade(cell.modifier);
        }
    }
}

fn fits() -> bool {
    terminal::size().is_ok_and(|(columns, rows)| columns >= LEAST.0 && rows >= LEAST.1)
}

impl Screen {
    pub fn start(bell: Bell) -> io::Result<Screen> {
        if console() {
            letters::enlarge(&letters::screen(), fits);
        }
        let kit = tui::Screen::start()?;
        Ok(Screen {
            terminal: Terminal::new(CrosstermBackend::new(io::stdout()))?,
            bell,
            _kit: kit,
        })
    }

    pub fn size(&self) -> (usize, usize) {
        let size = self.terminal.size();
        let found = size.map_or(LEAST, |size| (size.width, size.height));
        (usize::from(found.0), usize::from(found.1))
    }

    pub fn draw(&mut self, drawn: Drawn) -> io::Result<()> {
        self.terminal.draw(|frame| {
            let area: Rect = frame.area();
            frame.render_widget(Paragraph::new(drawn.lines), area);
            cleaned(frame);
            let (x, y) = (drawn.cursor.0 as u16, drawn.cursor.1 as u16);
            let last = (area.width.saturating_sub(1), area.height.saturating_sub(1));
            frame.set_cursor_position(Position::new(x.min(last.0), y.min(last.1)));
        })?;
        Ok(())
    }

    pub fn wait(&self, limit: Option<Duration>) -> bool {
        let mut both = [polled(libc::STDIN_FILENO), polled(self.bell.0.as_raw_fd())];
        let limit = limit.map_or(-1, |limit| limit.as_millis().min(60_000) as libc::c_int);
        unsafe { libc::poll(both.as_mut_ptr(), 2, limit) };
        self.bell.hush();
        both[0].revents & GONE == 0
    }

    pub fn key(&self) -> io::Result<Option<KeyEvent>> {
        while event::poll(Duration::ZERO)? {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => return Ok(Some(key)),
                _ => {}
            }
        }
        Ok(None)
    }
}
