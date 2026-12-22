use std::io;
use std::path::Path;

use os_core::answers::Wishes;
use os_core::drivers;
use os_core::layout::Ids;
use os_core::live::{self, Live};
use os_core::plan::Machine;
use os_core::report::{self, Recorded, Report, Seen};
use solanum_common::fs;
use solanum_common::words::t;

const MOST: u64 = 1 << 20;
const PROGRAMS: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

#[derive(Default)]
pub struct Given {
    lsblk: Option<String>,
    sfdisk: Option<String>,
    pvs: Option<String>,
    lspci: Option<String>,
    cmdline: Option<String>,
    livedev: Option<String>,
}

fn read(path: &str) -> Result<String, String> {
    fs::read_text(Path::new(path), MOST).map_err(|error| t("Can't read %s: %s", &[&path, &error]))
}

impl Given {
    pub fn of(options: &[String]) -> Option<Given> {
        let mut found = Given::default();
        let mut json = false;
        let mut rest = options.iter();
        while let Some(option) = rest.next() {
            let place = match option.as_str() {
                "--json" => {
                    json = true;
                    continue;
                }
                "--lsblk" => &mut found.lsblk,
                "--sfdisk" => &mut found.sfdisk,
                "--pvs" => &mut found.pvs,
                "--lspci" => &mut found.lspci,
                "--cmdline" => &mut found.cmdline,
                "--livedev" => &mut found.livedev,
                _ => return None,
            };
            *place = Some(rest.next()?.clone());
        }
        let others = [
            &found.sfdisk,
            &found.pvs,
            &found.lspci,
            &found.cmdline,
            &found.livedev,
        ];
        let alone = found.lsblk.is_none() && others.iter().any(|other| other.is_some());
        (json && !alone).then_some(found)
    }

    fn live(&self) -> Result<Live, String> {
        let cmdline = self.cmdline.as_deref().map(read).transpose()?;
        Ok(Live {
            started: cmdline.is_some_and(|line| live::started(&line)),
            device: self.livedev.clone(),
        })
    }

    fn report(&self, wishes: &Wishes) -> Result<Report, String> {
        let Some(lsblk) = &self.lsblk else {
            return report::live(wishes, PROGRAMS);
        };
        let mut machine = Machine::read()?;
        if let Some(lspci) = &self.lspci {
            machine.cards = drivers::listed(&read(lspci)?);
        }
        let listings = Recorded {
            lsblk: read(lsblk)?,
            sfdisk: self.sfdisk.as_deref().map(read).transpose()?,
            pvs: self.pvs.as_deref().map(read).transpose()?,
        };
        let seen = Seen::recorded(wishes, &listings, self.live()?, machine)?;
        Ok(report::report(wishes, &seen, &Ids::fresh()?))
    }
}

pub fn run(given: &Given) -> Result<(), String> {
    let wishes = report::asked(io::stdin().lock())?;
    given.report(&wishes)?.print()
}
