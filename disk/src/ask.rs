use std::env;
use std::io::{self, BufRead, IsTerminal, Write};
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

use os_core::{qr, recovery};
use solanum_common::events::{Event, Kind};

const LEAVING: [libc::c_int; 4] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

static SHOWN: AtomicPtr<libc::termios> = AtomicPtr::new(ptr::null_mut());

struct Hidden(libc::termios);

extern "C" fn leave(signal: libc::c_int) {
    let shown = SHOWN.load(Ordering::SeqCst);
    unsafe {
        if !shown.is_null() {
            libc::tcsetattr(0, libc::TCSANOW, shown);
        }
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

fn on_leaving(does: libc::sighandler_t) {
    for signal in LEAVING {
        unsafe { libc::signal(signal, does) };
    }
}

impl Hidden {
    fn new() -> Option<Hidden> {
        let mut shown: libc::termios = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(0, &mut shown) } != 0 {
            return None;
        }
        SHOWN.store(Box::into_raw(Box::new(shown)), Ordering::SeqCst);
        on_leaving(leave as extern "C" fn(libc::c_int) as libc::sighandler_t);
        let mut quiet = shown;
        quiet.c_lflag &= !libc::ECHO;
        quiet.c_lflag |= libc::ECHONL;
        unsafe { libc::tcsetattr(0, libc::TCSAFLUSH, &quiet) };
        Some(Hidden(shown))
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.0) };
        on_leaving(libc::SIG_DFL);
        let shown = SHOWN.swap(ptr::null_mut(), Ordering::SeqCst);
        if !shown.is_null() {
            drop(unsafe { Box::from_raw(shown) });
        }
    }
}

fn line() -> Option<String> {
    let mut line = String::new();
    let read = io::stdin().lock().read_line(&mut line).ok()?;
    (read > 0).then(|| line.trim_end_matches(['\n', '\r']).to_string())
}

fn painted(line: &str) -> String {
    match env::var_os("NO_COLOR").is_some_and(|set| !set.is_empty()) {
        true => line.to_string(),
        false => format!("\x1b[97;40m{line}\x1b[0m"),
    }
}

fn show(before: &str, key: &str, after: &str) {
    println!("\n{}\n", before.trim());
    for line in recovery::lines(key) {
        println!("  {line}");
    }
    let console = env::var("TERM").is_ok_and(|term| term == "linux");
    if let Some(code) = qr::lines(key, console).filter(|_| io::stdout().is_terminal()) {
        println!();
        code.iter().for_each(|line| println!("{}", painted(line)));
    }
    println!("\n{}", after.trim());
}

pub fn answer(event: &Event) -> Option<String> {
    let shown = recovery::found(&event.text)
        .and_then(|key| Some((key, event.text.split_once(key)?)))
        .map(|(key, (before, after))| show(before, key, after));
    match shown {
        Some(()) => eprint!("> "),
        None => eprint!("{}: ", event.text),
    }
    let _ = io::stderr().flush();
    let _hidden = match event.kind {
        Kind::Password => Hidden::new(),
        _ => None,
    };
    let given = line();
    if !io::stdin().is_terminal() {
        eprintln!();
    }
    given
}
