use std::cell::RefCell;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::rc::Rc;

use os_core::desk::{Desk, Lists, wishes_here};
use os_core::guard::{self, Wiping};
use os_core::kept::{self, Kept};
use solanum_common::look::gtk::prelude::*;
use solanum_common::look::gtk::{self, gio, glib};
use solanum_common::{log, look, words};
use solanum_os_gtk::access::Access;
use solanum_os_gtk::face::Face;
use solanum_os_gtk::screen;
use solanum_os_gtk::view::View;
use solanum_os_gtk::work::{Told, Worker};

const ID: &str = "org.solanumos.Installer";
const LOOK: &str = "installer";
const READERS: &str = "GTK_A11Y";
const BUS: &str = "org.a11y.Bus";
const BUS_WAIT: i32 = 10_000;

#[global_allocator]
static MEMORY: Wiping = Wiping;

thread_local! {
    static OPEN: RefCell<Option<Rc<View>>> = const { RefCell::new(None) };
}

fn open() -> Option<Rc<View>> {
    OPEN.with(|open| open.borrow().clone())
}

fn tell(told: Told) {
    glib::idle_add_once(move || {
        if let Some(view) = open() {
            view.told(told);
        }
    });
}

fn readers_bus() -> bool {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE);
    bus.is_ok_and(|bus| {
        bus.call_sync(
            Some(BUS),
            "/org/a11y/bus",
            BUS,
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
        "there's no accessibility bus, and the window couldn't start without one: {}",
        again.unwrap_or_else(|error| error)
    ));
}

fn show(app: &gtk::Application) {
    if open().is_some() {
        return;
    }
    let place = kept::place();
    let mut desk = Desk::new(wishes_here(), Lists::default());
    let kept = place.as_deref().and_then(Kept::read);
    let again = kept.is_some();
    if let Some(kept) = kept {
        desk.take_up(kept);
    }
    let access = Access::new(place.as_deref());
    let mut face = Face::new(desk, place, Box::new(Worker::new(tell)));
    if again {
        face.starts_again();
    }
    let view = View::new(app, face, access);
    OPEN.with(|open| open.replace(Some(view.clone())));
    view.start();
}

fn main() -> ExitCode {
    guard::no_core();
    log::start("solanum-os-gtk");
    words::start("solanum-os");
    without_readers();
    if let Err(why) = screen::fit() {
        log::warn(format_args!("the screen keeps its scale: {why}"));
    }
    glib::set_prgname(Some(ID));
    let app = gtk::Application::builder()
        .application_id(ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    look::start(&app, LOOK);
    app.connect_activate(show);
    let ran = app.run_with_args::<&str>(&[]);
    let ends = OPEN.with(|open| open.take()).map(|view| view.ends());
    match ends {
        Some(ends) if ran == glib::ExitCode::SUCCESS => ExitCode::from(ends),
        _ => ExitCode::FAILURE,
    }
}
