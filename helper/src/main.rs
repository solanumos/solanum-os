mod keep;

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
        .serve()
}
