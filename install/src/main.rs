use std::env;
use std::io;
use std::process::ExitCode;

use os_core::layout::Ids;
use os_core::report::{self, Seen};
use solanum_common::log;
use solanum_common::words::{self, t};

const PROGRAMS: &str = "/usr/sbin:/usr/bin:/sbin:/bin";
const REFUSED: u8 = 2;

fn plan() -> Result<(), String> {
    let wishes = report::asked(io::stdin().lock())?;
    let seen = Seen::read(&wishes)?;
    let report = report::report(&wishes, &seen, &Ids::fresh()?);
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

fn refused(why: &str) -> ExitCode {
    eprintln!("{why}");
    ExitCode::from(REFUSED)
}

fn main() -> ExitCode {
    words::start("solanum-os");
    unsafe { env::set_var("PATH", PROGRAMS) };
    let args: Vec<String> = env::args().skip(1).collect();
    if args != ["plan"] {
        return refused(&t("usage: os-install plan <REQUEST", &[]));
    }
    if unsafe { libc::geteuid() } != 0 {
        return refused(&t("%s works only as root", &[&"os-install"]));
    }
    log::start("os-install");
    match plan() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            log::error(&why);
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
