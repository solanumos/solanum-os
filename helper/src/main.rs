mod keep;
mod newest;

use std::process::ExitCode;

use os_core::kernels::RELEASE;
use solanum_common::privilege::Helper;
use solanum_common::words::{self, t};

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
        .serve()
}
