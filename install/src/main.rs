use std::env;
use std::fs::File;
use std::io;
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::panic;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

use os_core::apply::{self, FAILED, Places, REFUSED};
use os_core::disks::Disks;
use os_core::guard::{self, Wiping};
use os_core::hands::Face;
use os_core::here::{Here, PROGRAMS, clean_up};
use os_core::log::PACKED;
use os_core::report;
use os_core::request::{self, Request};
use os_core::sticks::{self, FOLDER, Moment, Paper, Save};
use os_core::turn;
use serde::de::DeserializeOwned;
use solanum_common::events::{self, Event, Kind};
use solanum_common::log;
use solanum_common::words::{self, t};

const USAGE: &str = "usage: os-install plan|apply|save-key|save-log <REQUEST";
const VERBS: [&str; 4] = ["plan", "apply", "save-key", "save-log"];
const ENDS: [libc::c_int; 4] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

#[global_allocator]
static MEMORY: Wiping = Wiping;

static ENDED: AtomicBool = AtomicBool::new(false);

struct Caller;

impl Face for Caller {
    fn say(&mut self, event: &Event) {
        events::send(event);
    }

    fn stopped(&mut self) -> bool {
        ENDED.load(Ordering::SeqCst) || events::stopped()
    }
}

extern "C" fn ended(_: libc::c_int) {
    ENDED.store(true, Ordering::SeqCst);
}

fn guard() {
    guard::no_core();
    unsafe {
        libc::umask(0o022);
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
        for signal in ENDS {
            libc::signal(
                signal,
                ended as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
    }
}

fn broken() {
    clean_up();
    let words = "The installer itself broke. What it had mounted and opened is closed again, and what it erased stays erased";
    events::send(&Event::new(Kind::Fail, &t(words, &[])));
}

fn mend() {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        before(info);
        if cfg!(panic = "abort") {
            broken();
        }
    }));
}

fn plan() -> Result<(), String> {
    let wishes = report::asked(io::stdin().lock())?;
    let _held = turn::mine("os-install")?;
    let report = report::live(&wishes, PROGRAMS)?;
    let why: Vec<&str> = report
        .refusals
        .iter()
        .map(|each| each.why.as_str())
        .collect();
    log::info(format_args!(
        "plan for {:?}: ready {}, refused for {why:?}",
        wishes.disk, report.ready
    ));
    report.print()
}

fn asked<T: DeserializeOwned>() -> Result<T, String> {
    let input = ManuallyDrop::new(unsafe { File::from_raw_fd(0) });
    request::parse(&request::line(&*input)?)
}

fn apply() -> Result<u8, String> {
    guard();
    let request: Request = asked()?;
    let _held = turn::mine("os-install")?;
    mend();
    log::info(format_args!(
        "apply on {:?} begins",
        request.answers.wishes.disk
    ));
    let install = || {
        apply::apply(
            &request,
            &mut Here::default(),
            &mut Caller,
            &Places::default(),
        )
    };
    let code = panic::catch_unwind(install).unwrap_or_else(|_| {
        broken();
        FAILED
    });
    log::info(format_args!("apply ends with code {code}"));
    Ok(code)
}

fn save(verb: &str) -> Result<String, String> {
    guard();
    let asked: Save = asked()?;
    let _held = turn::mine("os-install")?;
    let stick = sticks::find(&Disks::read()?, &asked)?;
    let paper = match verb {
        "save-key" => Paper::key(&asked, Moment::now()),
        _ => Paper::log(Path::new(PACKED), Moment::now()),
    }?;
    sticks::keep(&mut Here::default(), &stick, Path::new(FOLDER), &paper)?;
    log::info(format_args!("{verb} put {} on {}", paper.name, stick.path));
    Ok(t("Saved to %s as %s", &[&stick.name, &paper.name]))
}

fn saved(verb: &str) -> ExitCode {
    let (kind, text, code) = match save(verb) {
        Ok(text) => (Kind::Ok, text, ExitCode::SUCCESS),
        Err(why) => (Kind::Fail, why, ExitCode::FAILURE),
    };
    events::send(&Event::new(kind, &text));
    code
}

fn refused(why: &str) -> ExitCode {
    eprintln!("{why}");
    ExitCode::from(REFUSED)
}

fn main() -> ExitCode {
    words::start("solanum-os");
    unsafe { env::set_var("PATH", PROGRAMS) };
    let args: Vec<String> = env::args().skip(1).collect();
    let verb = match args.as_slice() {
        [verb] if VERBS.contains(&verb.as_str()) => verb.as_str(),
        _ => return refused(&t(USAGE, &[])),
    };
    if unsafe { libc::geteuid() } != 0 {
        return refused(&t("%s works only as root", &[&"os-install"]));
    }
    log::start("os-install");
    if verb == "apply" {
        return ExitCode::from(apply().unwrap_or_else(|why| {
            log::warn(&why);
            events::send(&Event::new(Kind::Fail, &why));
            REFUSED
        }));
    }
    if verb != "plan" {
        return saved(verb);
    }
    match plan() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            log::error(&why);
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
