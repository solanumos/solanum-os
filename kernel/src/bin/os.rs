use std::env;
use std::process::ExitCode;

use os_core::kernels::{self, Kernel, Kernels, Start};
use os_core::look::{self, Fit};
use os_core::places::Places;
use os_core::{state, unconfirmed};
use solanum_common::events::Kind;
use solanum_common::privilege::{self, DISMISSED, NOT_ALLOWED};
use solanum_common::words::{self, t};

const LONGEST: usize = 300;
const IMAGE: &str = "boot-image";

fn told(id: &str, group: &str, status: &str, [text, fix, offer]: [&str; 3]) {
    let short: String = text.chars().take(LONGEST).collect();
    let mut fields = vec![id, group, status, &short, fix, offer];
    while fields.last() == Some(&"") {
        fields.pop();
    }
    println!("{}", fields.join("\t"));
}

fn finding(id: &str, status: &str, text: &str, fix: &str, offer: &str) {
    told(id, "packages", status, [text, fix, offer]);
}

fn recovery() {
    if !unconfirmed::left(&Places::default()) {
        return;
    }
    let text = t(
        "Nobody has typed back the recovery key that opens the disk",
        &[],
    );
    let fix =
        "solanum-disk key check checks the one you kept, and solanum-disk key make makes a new one";
    told("recovery-key", "storage", "warn", [&text, &t(fix, &[]), ""]);
}

fn kept(found: &Kernels) {
    let Some(newest) = found.newest() else {
        return;
    };
    let say = |status: &str, text: &str, fix: &str| finding("kept-kernel", status, text, fix, "");
    let try_it = "Try it: restart, press Esc right after the laptop's logo, open Advanced options and pick %s. If it works, solanum-kernel newest starts the newest from then on";
    match &found.starts {
        Start::Kernel(kept) if kept == newest => say(
            "pass",
            &t("The kept kernel, %s, is the newest", &[kept]),
            "",
        ),
        Start::Kernel(kept) if found.has(kept) => say(
            "warn",
            &t("You keep the kernel %s, and %s is newer", &[kept, &newest]),
            &t(try_it, &[&newest]),
        ),
        Start::Kernel(kept) => say(
            "warn",
            &t(
                "GRUB's settings name the kernel %s, which isn't in /boot",
                &[kept],
            ),
            &kernels::way_back(&Places::default()),
        ),
        Start::Newest | Start::Entry(_) => {}
    }
}

fn refused(found: &Kernels) {
    let (Some(newest), Some(first)) = (found.newest(), found.first.as_deref()) else {
        return;
    };
    if newest != first {
        let words =
            "The newest kernel, %s, has no boot image made for it, so the computer starts %s";
        let fix = match found.kernels.last().and_then(Kernel::builder) {
            Some(command) => t("%s builds one, or says why it can't", &[&command]),
            None => t(
                "Install it again, which builds one or says why it can't",
                &[],
            ),
        };
        let words = t(words, &[&newest, &first]);
        finding("newest-kernel", "warn", &words, &fix, "");
    }
}

fn image(found: &Kernels) {
    let places = Places::default();
    let state = state::read(&places);
    let Some(release) = found.starting() else {
        return;
    };
    if state.root.is_err() || !places.dracut() {
        return;
    }
    let build = t("Build it again", &[]);
    let first = t("Build it again before you restart", &[]);
    match look::fit(&places, &release) {
        Fit::Starts { pin: false } if state.tpm => finding(
            IMAGE,
            "warn",
            &t(
                "The boot image for %s asks for the disk password, not your PIN",
                &[&release],
            ),
            &t("Build it again, and it asks for the PIN", &[]),
            &build,
        ),
        Fit::Starts { .. } => finding(
            IMAGE,
            "pass",
            &t(
                "The boot image for %s holds what the start needs",
                &[&release],
            ),
            "",
            "",
        ),
        Fit::Splash(why) => finding(
            IMAGE,
            "fail",
            &why,
            &t(
                "Turn the splash on before you restart: the disk password can be typed there",
                &[],
            ),
            &t("Turn the splash on", &[]),
        ),
        Fit::Lacks(why) => finding(IMAGE, "fail", &why, &first, &build),
        Fit::Missing => finding(
            IMAGE,
            "fail",
            &t("%s has no boot image in /boot", &[&release]),
            &first,
            &build,
        ),
        Fit::Older => finding(
            IMAGE,
            "warn",
            &t(
                "The boot image for %s is older than your keyboard's settings, so the start may ask for the disk password on another layout",
                &[&release],
            ),
            &first,
            &build,
        ),
        Fit::Unseen => finding(
            IMAGE,
            "skip",
            &t(
                "The boot image for %s hasn't been looked at since it was made: only root can read it",
                &[&release],
            ),
            "",
            "",
        ),
    }
}

fn mend() -> Result<(), String> {
    let places = Places::default();
    let release = kernels::read(&places)?.starting().unwrap_or_default();
    let root = privilege::root("os");
    let root = match look::fit(&places, &release) {
        Fit::Splash(_) => root.verb("boot-splash", &["on"]),
        _ => root.verb("boot-image", &[]),
    };
    let mut events = root
        .run()
        .map_err(|error| t("Can't start os-helper: %s", &[&error]))?;
    let failed = events
        .by_ref()
        .filter(|event| event.kind == Kind::Fail)
        .last();
    let ending = events.end();
    match (ending.code, failed) {
        (Some(0), _) if ending.ok() => Ok(()),
        (Some(DISMISSED | NOT_ALLOWED), _) => {
            Err(t("No administrator allowed it, so nothing changed", &[]))
        }
        (_, Some(event)) => Err(event.text),
        _ => Err(ending.to_string()),
    }
}

fn main() -> ExitCode {
    words::start("solanum-os");
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        [] => {
            recovery();
            match kernels::read(&Places::default()) {
                Ok(found) => {
                    kept(&found);
                    refused(&found);
                    image(&found);
                }
                Err(why) => finding("kept-kernel", "skip", &why, "", ""),
            }
            Ok(())
        }
        ["fix", IMAGE] => mend(),
        _ => Err(t("os offers no fix: %s", &[&args.join(" ")])),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
