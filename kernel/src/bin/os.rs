use std::env;
use std::process::ExitCode;

use os_core::graphics::{Aside, Graphics};
use os_core::kernels::{self, Kernel, Kernels, Lack, Start};
use os_core::look::{self, Fit};
use os_core::places::Places;
use os_core::{state, unconfirmed};
use solanum_common::events::Kind;
use solanum_common::privilege::{self, DISMISSED, NOT_ALLOWED};
use solanum_common::words::{self, t};

const LONGEST: usize = 800;
const IMAGE: &str = "boot-image";
const AGAIN: &str = "Install it again, which builds one or says why it can't";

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
    if newest != first && found.lack == Lack::Driver {
        let words = "NVIDIA's driver isn't built for the newest kernel, %s, so the computer goes on starting %s";
        let fix = "Updates of the driver bring the kernel along. sudo dkms autoinstall -k %s tries again now, or says why it can't";
        let words = t(words, &[&newest, &first]);
        finding("newest-kernel", "warn", &words, &t(fix, &[&newest]), "");
    } else if newest != first {
        let words = match found.starting().as_deref() == Some(first) {
            true => t(
                "The newest kernel, %s, has no boot image made for it, so the computer starts %s",
                &[&newest, &first],
            ),
            false => t(
                "The newest kernel, %s, has no boot image made for it",
                &[&newest],
            ),
        };
        let fix = match found.kernels.last().and_then(Kernel::builder) {
            Some(command) => t("%s builds one, or says why it can't", &[&command]),
            None => t(AGAIN, &[]),
        };
        finding("newest-kernel", "warn", &words, &fix, "");
    }
}

fn driver() {
    let now = Graphics::of(&Places::default(), Vec::new());
    let Some(version) = now.version else {
        return;
    };
    let (words, fix) = match now.aside {
        Some(Aside::Failed) => (
            "No desktop came up with NVIDIA's driver %s on Linux %s, so nouveau is used",
            "solanum-driver nvidia gives it another try",
        ),
        Some(Aside::Unbuilt) => (
            "NVIDIA's driver %s isn't built for Linux %s, so nouveau is used",
            "solanum-driver nvidia builds it, or says why it can't",
        ),
        Some(Aside::Unnoted) => (
            "The disk was full when NVIDIA's driver %s was to start on Linux %s, so nouveau is used",
            "Make room on the disk, and restart",
        ),
        _ => ("NVIDIA's driver %s is built for Linux %s", ""),
    };
    let status = if fix.is_empty() { "pass" } else { "warn" };
    let words = t(words, &[&version, &now.kernel]);
    let fix = Some(fix).filter(|fix| !fix.is_empty());
    let fix = fix.map_or_else(String::new, |fix| t(fix, &[]));
    told("nvidia-driver", "packages", status, [&words, &fix, ""]);
}

fn image(found: &Kernels) {
    let places = Places::default();
    let state = state::read(&places);
    let Some(release) = found.starting() else {
        return;
    };
    let looks = state.root.is_ok() && places.dracut();
    let fit = looks.then(|| look::fit(&places, &release));
    let mut kernels = found.kernels.iter();
    let kernel = kernels.find(|kernel| kernel.release == release);
    let older = kernel.is_some_and(|kernel| kernel.newer_than_its_image(&places));
    if older && !matches!(fit, Some(Fit::Lacks(_) | Fit::Splash(_))) {
        let words =
            "The boot image for %s is from before that kernel, which may not take its drivers";
        finding(IMAGE, "fail", &t(words, &[&release]), &t(AGAIN, &[]), "");
        return;
    }
    let Some(fit) = fit else {
        return;
    };
    let build = t("Build it again", &[]);
    let first = t("Build it again before you restart", &[]);
    match fit {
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
                    driver();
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
