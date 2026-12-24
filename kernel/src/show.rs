use std::process::ExitCode;

use os_core::kernels::{self, Kernels, Lack, Start};
use os_core::places::Places;
use serde_json::json;
use solanum_common::words::t;

fn marks(kernels: &Kernels, release: &str) -> String {
    let mut marks = Vec::new();
    if kernels.running.as_deref() == Some(release) {
        marks.push(t("running", &[]));
    }
    if kernels.named(&kernels.starts).as_deref() == Some(release) {
        marks.push(t("starts", &[]));
    }
    let once = kernels.once.as_ref().and_then(|once| kernels.named(once));
    if once.as_deref() == Some(release) {
        marks.push(t("starts next time", &[]));
    }
    marks.join(", ")
}

fn starts(kernels: &Kernels) -> Option<String> {
    let (newest, first) = (kernels.newest()?, kernels.first.as_deref()?);
    Some(match &kernels.starts {
        Start::Newest if first != newest && kernels.lack == Lack::Driver => t(
            "The computer starts %s, since NVIDIA's driver isn't built for the newest kernel, %s.",
            &[&first, &newest],
        ),
        Start::Newest if first != newest => t(
            "The computer starts %s, since the newest kernel, %s, has no boot image made for it.",
            &[&first, &newest],
        ),
        Start::Newest => t("The computer starts the newest kernel, %s.", &[&newest]),
        Start::Kernel(release) if kernels.has(release) => t(
            "The computer starts %s every time, as GRUB's settings say.",
            &[release],
        ),
        Start::Kernel(release) => t("GRUB's settings name %s, which isn't in /boot.", &[release]),
        Start::Entry(entry) => t("The computer starts GRUB's menu entry %s.", &[entry]),
    })
}

fn notes(kernels: &Kernels) -> Vec<String> {
    let mut notes: Vec<String> = starts(kernels).into_iter().collect();
    if let Some(once) = kernels.once.as_ref().and_then(|once| kernels.named(once)) {
        notes.push(t(
            "At the next start only, the computer starts %s.",
            &[&once],
        ));
    }
    if let Some(running) = kernels.running.as_ref().filter(|now| !kernels.has(now)) {
        notes.push(t("You're running %s, which isn't in /boot.", &[running]));
    }
    notes
}

fn json(kernels: &Kernels) -> String {
    let starts = kernels.named(&kernels.starts);
    let once = kernels.once.as_ref().and_then(|once| kernels.named(once));
    let rows: Vec<_> = kernels
        .kernels
        .iter()
        .map(|kernel| {
            let is = |release: &Option<String>| release.as_deref() == Some(&kernel.release);
            let marks = Some(marks(kernels, &kernel.release)).filter(|words| !words.is_empty());
            json!({"release": kernel.release, "package": kernel.package, "version": kernel.version,
                "running": is(&kernels.running), "starts": is(&starts), "next_start": is(&once),
                "marks": marks})
        })
        .collect();
    json!({"kernels": rows, "running": kernels.running, "newest": kernels.newest(),
        "starts": starts, "starts_newest": kernels.starts == Start::Newest, "next_start": once})
    .to_string()
}

pub fn list(json_wanted: bool) -> ExitCode {
    let kernels = match kernels::read(&Places::default()) {
        Ok(found) => found,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    if json_wanted {
        println!("{}", json(&kernels));
        return ExitCode::SUCCESS;
    }
    if kernels.kernels.is_empty() {
        println!("{}", t("There's no kernel in /boot.", &[]));
    } else {
        println!("{}", t("Kernels, newest last:", &[]));
    }
    for kernel in &kernels.kernels {
        let line = format!("  {}  {}", kernel.release, marks(&kernels, &kernel.release));
        println!("{}", line.trim_end());
    }
    for note in notes(&kernels) {
        println!("{note}");
    }
    ExitCode::SUCCESS
}
