mod boot;
mod disk;
mod driver;
mod keep;
mod newest;
mod once;

use std::process::ExitCode;
use std::time::Duration;

use os_core::kernels::RELEASE;
use os_core::options::WORD;
use os_core::paint::PAIR;
use solanum_common::privilege::Helper;
use solanum_common::words::{self, t};

const MENU: &str = "hidden|shown|same";
const SECONDS: &str = "[1-9]|[12][0-9]|30";
const MOST: usize = 20;
const COLOURS: usize = 4;
const ASKS: Duration = Duration::from_secs(30 * 60);
const DRIVER: Duration = Duration::from_secs(4 * 60 * 60);

fn main() -> ExitCode {
    words::start("solanum-os");
    Helper::new("os")
        .verb("keep-kernel", RELEASE, keep::run)
        .describe(
            &t("Choose the kernel the computer starts", &[]),
            &t(
                "Choosing the kernel the computer starts needs an administrator",
                &[],
            ),
        )
        .verb("newest-kernel", "", newest::run)
        .describe(
            &t("Start the newest kernel again", &[]),
            &t(
                "Starting the newest kernel again needs an administrator",
                &[],
            ),
        )
        .verb("once-kernel", RELEASE, once::run)
        .describe(
            &t("Start a kernel at the next start only", &[]),
            &t(
                "Choosing the kernel for the next start needs an administrator",
                &[],
            ),
        )
        .verb("boot-menu", MENU, boot::menu)
        .then(SECONDS)
        .takes(1..=2)
        .describe(
            &t("Show or hide GRUB's menu", &[]),
            &t("Changing GRUB's menu needs an administrator", &[]),
        )
        .verb("boot-splash", "on|off", boot::splash)
        .describe(
            &t("Turn the splash on or off", &[]),
            &t("Turning the splash on or off needs an administrator", &[]),
        )
        .verb("boot-theme", PAIR, boot::theme)
        .takes(0..=COLOURS)
        .describe(
            &t("Change the colours of the boot menu and the splash", &[]),
            &t(
                "Changing the colours of the boot menu and the splash needs an administrator",
                &[],
            ),
        )
        .verb("boot-options-add", WORD, boot::add)
        .takes(1..=MOST)
        .describe(
            &t("Add kernel options", &[]),
            &t("Adding kernel options needs an administrator", &[]),
        )
        .verb("boot-options-remove", WORD, boot::remove)
        .takes(1..=MOST)
        .describe(
            &t("Remove kernel options", &[]),
            &t("Removing kernel options needs an administrator", &[]),
        )
        .verb("disk-password", "", disk::password)
        .within(ASKS)
        .describe(
            &t("Change the disk password", &[]),
            &t("Changing the disk password needs an administrator", &[]),
        )
        .verb("disk-key-make", "", disk::make_key)
        .within(ASKS)
        .describe(
            &t("Make a recovery key for the disk", &[]),
            &t("Making a recovery key needs an administrator", &[]),
        )
        .verb("disk-key-remove", "", disk::remove_key)
        .within(ASKS)
        .describe(
            &t("Remove the disk's recovery key", &[]),
            &t("Removing the recovery key needs an administrator", &[]),
        )
        .verb("disk-key-check", "", disk::check_key)
        .within(ASKS)
        .describe(
            &t("Check the disk's recovery key", &[]),
            &t("Checking the recovery key needs an administrator", &[]),
        )
        .verb("disk-tpm-on", "", disk::tpm_on)
        .within(ASKS)
        .describe(
            &t("Unlock the disk with the TPM and a PIN", &[]),
            &t("Turning TPM unlock on needs an administrator", &[]),
        )
        .verb("disk-tpm-off", "", disk::tpm_off)
        .within(ASKS)
        .describe(
            &t("Stop unlocking the disk with the TPM", &[]),
            &t("Turning TPM unlock off needs an administrator", &[]),
        )
        .verb("boot-image", "", disk::image)
        .describe(
            &t("Build the boot image again", &[]),
            &t("Building the boot image needs an administrator", &[]),
        )
        .verb("driver", "nvidia|nouveau", driver::run)
        .within(DRIVER)
        .describe(
            &t("Choose the driver of an NVIDIA card", &[]),
            &t(
                "Choosing the driver of an NVIDIA card needs an administrator",
                &[],
            ),
        )
        .verb("look", "", disk::look)
        .describe(
            &t("Look at the disk's keys and the boot images", &[]),
            &t(
                "Looking at the disk's keys and the boot images needs an administrator",
                &[],
            ),
        )
        .serve()
}
