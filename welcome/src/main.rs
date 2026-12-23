mod art;
mod board;
mod canvas;
mod chords;
mod colours;
mod crop;
mod front;
mod hello;
mod ink;
mod keys;
mod network;
mod pictures;
mod recovery;
mod seen;
mod sheet;
mod spread;
mod stage;
mod themes;
mod tools;
mod wifi;
mod window;

use std::cell::RefCell;
use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::rc::Rc;

use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gio, glib};
use solanum_common::{log, look, words};

use window::Window;

const ID: &str = "org.solanumos.Welcome";
const USAGE: &str = "usage: solanum-welcome [--show | --first]
--first opens it only if it was never seen";
const REFUSED: i32 = 2;
const READERS: &str = "GTK_A11Y";
const BUS_WAIT: i32 = 3000;

thread_local! {
    static OPEN: RefCell<Option<Rc<Window>>> = const { RefCell::new(None) };
}

fn open() -> Option<Rc<Window>> {
    OPEN.with(|open| open.borrow().clone())
}

fn readers_bus() -> bool {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE);
    let name = "org.a11y.Bus";
    bus.is_ok_and(|bus| {
        bus.call_sync(
            Some(name),
            "/org/a11y/bus",
            name,
            "GetAddress",
            None,
            None,
            gio::DBusCallFlags::NONE,
            BUS_WAIT,
            gio::Cancellable::NONE,
        )
        .is_ok()
    })
}

fn without_readers() {
    if std::env::var_os(READERS).is_some() || readers_bus() {
        return;
    }
    let again = std::env::current_exe().map(|program| {
        Command::new(program)
            .args(std::env::args_os().skip(1))
            .env(READERS, "none")
            .exec()
    });
    log::warn(format_args!(
        "there's no accessibility bus, and the welcome couldn't start without one: {}",
        again.unwrap_or_else(|error| error)
    ));
}

fn show(app: &gtk::Application) {
    if let Some(window) = open() {
        window.present();
        front::come();
        return;
    }
    let window = Window::open(app);
    window.at_the_end(|| OPEN.with(|open| drop(open.take())));
    OPEN.with(|open| open.replace(Some(window)));
}

fn main() -> glib::ExitCode {
    log::start("solanum-welcome");
    words::start("solanum-os");
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
    let args: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
    match args.as_slice() {
        [] | ["--show"] => {}
        ["--first"] if seen::already() => return glib::ExitCode::SUCCESS,
        ["--first"] => {}
        ["-h" | "--help"] => {
            println!("{}", words::t(USAGE, &[]));
            return glib::ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("{}", words::t(USAGE, &[]));
            return glib::ExitCode::from(REFUSED);
        }
    }
    without_readers();
    glib::set_prgname(Some(ID));
    let app = gtk::Application::builder().application_id(ID).build();
    look::start(&app, "os");
    app.connect_activate(show);
    app.run_with_args::<&str>(&[])
}
