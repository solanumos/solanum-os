use std::env;
use std::process::ExitCode;

use os_core::kernels::{self, Start};
use solanum_common::words::{self, t};

fn finding(status: &str, text: &str, fix: &str) {
    let mut fields = vec!["kept-kernel", "packages", status, text];
    if !fix.is_empty() {
        fields.push(fix);
    }
    println!("{}", fields.join("\t"));
}

fn main() -> ExitCode {
    words::start("solanum-os");
    let args: Vec<String> = env::args().skip(1).collect();
    if !args.is_empty() {
        eprintln!("{}", t("os offers no fix: %s", &[&args.join(" ")]));
        return ExitCode::FAILURE;
    }
    let found = match kernels::read() {
        Ok(found) => found,
        Err(why) => {
            finding("skip", &why, "");
            return ExitCode::SUCCESS;
        }
    };
    let Some(newest) = found.newest() else {
        return ExitCode::SUCCESS;
    };
    let try_it = "Try it: restart, press Esc right after the laptop's logo, open Advanced options and pick %s. If it works, solanum-kernel newest starts the newest from then on";
    match &found.starts {
        Start::Kernel(kept) if kept == newest => finding(
            "pass",
            &t("The kept kernel, %s, is the newest", &[kept]),
            "",
        ),
        Start::Kernel(kept) if found.has(kept) => finding(
            "warn",
            &t("You keep the kernel %s, and %s is newer", &[kept, &newest]),
            &t(try_it, &[&newest]),
        ),
        Start::Kernel(kept) => finding(
            "warn",
            &t(
                "GRUB's settings name the kernel %s, which isn't in /boot",
                &[kept],
            ),
            &t("solanum-kernel newest starts the newest again", &[]),
        ),
        Start::Newest | Start::Entry(_) => {}
    }
    ExitCode::SUCCESS
}
