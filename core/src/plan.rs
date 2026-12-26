use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::{Serialize, Serializer};
use solanum_common::words::t;

use crate::answers::Wishes;
use crate::bootimage;
use crate::commands::{self, Command, Gone, MAKES_KEYMAPS, POOL_LIST, TARGET};
use crate::confirm;
use crate::disks::Device;
use crate::drivers::{self, Card, Driver};
use crate::holds::Holds;
use crate::kernels::{self, BOOT};
use crate::layout::{Ids, MAPPER};
use crate::texts;

pub const LOG: &str = "/target/var/log/solanum/install";
const TITLES: [&str; 15] = [
    "Let go of the disk",
    "Make the partitions",
    "Encrypt the disk",
    "Make the filesystem",
    "Copy the system",
    "Write fstab and crypttab",
    "Give the computer its own identity",
    "Make your account",
    "Set the name, time zone, keyboard and language",
    "Install the graphics driver",
    "Build the boot image",
    "Install the boot loader",
    "Take the first restore point",
    "Keep the log",
    "Close the new system",
];
const LISTS_DISKS: &str = "lsblk";
const LISTS_IMAGE: &str = "lsinitrd";
const BOOT_ORDER: &str = "efibootmgr";
const KEY: &str = "/usr/share/keyrings/solanum.asc";
const OPENS_DISK: &str = "/etc/dracut.conf.d/solanum-disk.conf";
const OPENS: &str =
    include_str!("../../package/solanum-system/files/usr/share/solanum/system/disk.conf");
const CONSOLE_LETTERS: &str = "CHARMAP=\"UTF-8\"";
const GRUB_NAME: &str = "GRUB_DISTRIBUTOR=Debian";
const GRUB_ANSWERS: &str = "/run/solanum-grub.answers";
const GRUB_FALLBACK: &str = "grub-efi-amd64 grub2/force_efi_extra_removable boolean true\n";
const STARTS_NOTHING: &str = "#!/bin/sh\nexit 101\n";
const NO_DRIVER: &str = "NVIDIA's driver didn't install, so the computer uses nouveau, the open-source driver. The install's log says why";
const NO_POINT: &str = "The first restore point wasn't taken. After the restart, solanum-restore setup takes it, or says why it can't";
const NO_LOG: &str =
    "The install's log couldn't go into the new system, so it's gone after the restart";
const ADMIN: &str = "sudo";
const GROUPS: [&str; 9] = [
    "adm",
    "audio",
    "bluetooth",
    "lpadmin",
    "netdev",
    "plugdev",
    ADMIN,
    "users",
    "video",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub release: String,
    pub groups: Vec<String>,
    pub languages: Vec<String>,
    pub cards: Vec<Card>,
    pub nvidia: Option<String>,
    pub ssh: bool,
    pub certificate: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Same {
    pub path: String,
    pub id: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Work {
    Run(Command),
    Write {
        path: String,
        #[serde(serialize_with = "octal")]
        mode: u32,
        text: String,
    },
    Link {
        path: String,
        to: String,
    },
    TurnOn {
        path: String,
        line: String,
    },
    Set {
        path: String,
        line: String,
    },
    Remove {
        folder: String,
        start: String,
    },
    SameDisk(Same),
    LetGo {
        disk: String,
        held: Gone,
        run: Command,
    },
    Unused {
        path: String,
    },
    Name {
        disk: Same,
        root: String,
        run: Command,
    },
    BootImage {
        release: String,
        mapper: String,
        uuid: String,
        image: String,
        keyboard: String,
    },
    KeepBootOrder,
    PutBootOrderBack,
    KeepPackages,
    TakePackagesOut,
    KeepLog {
        folder: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    pub number: usize,
    pub title: String,
    pub without: Option<String>,
    pub work: Vec<Work>,
    pub instead: Vec<Work>,
    pub undo: Vec<Work>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Plan {
    pub ids: Ids,
    pub steps: Vec<Step>,
}

fn octal<S: Serializer>(mode: &u32, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&format!("{mode:04o}"))
}

fn run(all: Vec<Command>) -> Vec<Work> {
    all.into_iter().map(Work::Run).collect()
}

fn inside(path: &str) -> String {
    format!("{TARGET}{path}")
}

fn write(path: &str, text: String) -> Work {
    Work::Write {
        path: inside(path),
        mode: 0o644,
        text,
    }
}

fn link(path: &str, to: &str) -> Work {
    Work::Link {
        path: inside(path),
        to: to.to_string(),
    }
}

fn remove(folder: &str, start: &str) -> Work {
    Work::Remove {
        folder: inside(folder),
        start: start.to_string(),
    }
}

pub fn titles() -> Vec<String> {
    TITLES.iter().map(|title| t(title, &[])).collect()
}

fn step(work: Vec<Work>) -> Step {
    Step {
        number: 0,
        title: String::new(),
        without: None,
        work,
        instead: Vec::new(),
        undo: Vec::new(),
    }
}

impl Same {
    pub fn of(disk: &Device) -> Same {
        Same {
            path: disk.path.clone(),
            id: disk.id(),
            size: disk.size,
        }
    }

    pub fn is(&self, disk: &Device) -> bool {
        Same::of(disk) == *self && !self.id.is_empty()
    }
}

impl Work {
    fn program(&self) -> Option<&str> {
        match self {
            Work::Run(run) | Work::LetGo { run, .. } | Work::Name { run, .. } => Some(run.runs()),
            Work::SameDisk(_) => Some(LISTS_DISKS),
            Work::BootImage { .. } => Some(LISTS_IMAGE),
            Work::KeepBootOrder | Work::PutBootOrderBack => Some(BOOT_ORDER),
            _ => None,
        }
    }
}

impl Machine {
    pub fn read() -> Result<Machine, String> {
        let releases = kernels::releases(Path::new(BOOT));
        let newest = releases.last().cloned().or_else(kernels::running);
        let text = |path: &str| fs::read_to_string(path).unwrap_or_default();
        Ok(Machine {
            release: newest.ok_or_else(|| t("There's no kernel in /boot", &[]))?,
            groups: groups(&text("/etc/group")),
            languages: texts::languages(&text("/etc/locale.gen")),
            cards: drivers::cards(),
            nvidia: drivers::on_stick(),
            ssh: Path::new("/usr/sbin/sshd").exists(),
            certificate: Path::new("/usr/sbin/make-ssl-cert").exists(),
        })
    }

    pub fn has_admins(&self) -> bool {
        self.groups.iter().any(|group| group == ADMIN)
    }

    pub fn driver(&self, wishes: &Wishes) -> Driver {
        match drivers::driver(&self.cards) {
            Driver::Nvidia if wishes.free_driver || self.nvidia.is_none() => Driver::Nouveau,
            driver => driver,
        }
    }
}

impl Plan {
    pub fn programs(&self) -> BTreeSet<String> {
        let crucial = self.steps.iter().filter(|step| step.without.is_none());
        let work = crucial.flat_map(|step| step.work.iter().chain(&step.undo));
        let programs = work.filter_map(Work::program).chain([MAKES_KEYMAPS]);
        programs.map(str::to_string).collect()
    }
}

pub fn groups(table: &str) -> Vec<String> {
    let there = |name: &&str| {
        table
            .lines()
            .any(|line| line.split(':').next() == Some(name))
    };
    let wanted = GROUPS.iter().copied().filter(there);
    wanted.map(str::to_string).collect()
}

fn let_go(disk: &Device, holds: &Holds) -> Step {
    let mut work = vec![
        Work::SameDisk(Same::of(disk)),
        Work::Run(commands::check_image()),
    ];
    let held = commands::let_go(disk, holds).into_iter();
    work.extend(held.map(|(held, run)| Work::LetGo {
        disk: disk.kname.clone(),
        held,
        run,
    }));
    work.push(Work::Run(commands::settle()));
    work.push(Work::SameDisk(Same::of(disk)));
    work.push(Work::Unused {
        path: disk.path.clone(),
    });
    step(work)
}

fn partitions(disk: &Device, ids: &Ids) -> Step {
    let mut all = vec![commands::wipe(disk)];
    all.extend(commands::divide(disk, ids));
    all.extend(commands::start_partitions(ids));
    step(run(all))
}

fn encryption(ids: &Ids, wishes: &Wishes) -> Step {
    let mut encrypt = step(run(commands::encrypt(ids, wishes.key)));
    encrypt.undo = run(vec![commands::close_disk()]);
    encrypt
}

fn system(ids: &Ids) -> Step {
    let mut all = commands::make_system(ids);
    all.extend(commands::mount_system(ids));
    let mut system = step(run(all));
    system.undo = run(vec![commands::unmount_system()]);
    system
}

fn tables(ids: &Ids) -> Step {
    let work = vec![
        write("/etc/fstab", ids.fstab()),
        write("/etc/crypttab", ids.crypttab()),
        write(OPENS_DISK, OPENS.to_string()),
    ];
    step(work)
}

fn identity(machine: &Machine) -> Step {
    let mut work = run(commands::enter());
    work.push(remove("/var/lib/systemd", "random-seed"));
    work.push(remove("/var/lib/systemd", "credential.secret"));
    work.push(remove("/var/lib/dbus", "machine-id"));
    work.push(Work::Write {
        path: inside("/etc/machine-id"),
        mode: 0o444,
        text: String::new(),
    });
    work.push(Work::Run(commands::new_machine_id()));
    work.push(remove("/etc/ssh", "ssh_host_"));
    if machine.ssh {
        work.push(Work::Run(commands::new_host_keys()));
    }
    if machine.certificate {
        work.push(remove("/etc/ssl/private", "ssl-cert-snakeoil.key"));
        work.push(Work::Run(commands::new_certificate()));
    }
    step(work)
}

fn account(wishes: &Wishes, machine: &Machine) -> Step {
    let all = commands::make_account(&wishes.user, &wishes.name, &machine.groups);
    step(run(all))
}

fn words(wishes: &Wishes, machine: &Machine) -> Step {
    let zone = format!("/usr/share/zoneinfo/{}", wishes.zone);
    let mut work = vec![
        write("/etc/hostname", format!("{}\n", wishes.host)),
        write("/etc/hosts", texts::hosts(&wishes.host)),
        link("/etc/localtime", &zone),
        write("/etc/timezone", format!("{}\n", wishes.zone)),
        write("/etc/default/keyboard", texts::keyboard(&wishes.keyboard)),
        link("/etc/vconsole.conf", "default/keyboard"),
        Work::Set {
            path: inside("/etc/default/console-setup"),
            line: CONSOLE_LETTERS.to_string(),
        },
        Work::Run(commands::save_keymap()),
        write("/etc/locale.conf", format!("LANG={}\n", wishes.locale)),
        link("/etc/default/locale", "../locale.conf"),
    ];
    let line = format!("{} UTF-8", wishes.locale);
    if !machine.languages.contains(&line) {
        work.push(Work::TurnOn {
            path: inside("/etc/locale.gen"),
            line,
        });
        work.push(Work::Run(commands::make_languages()));
    }
    step(work)
}

fn graphics(wishes: &Wishes, machine: &Machine) -> Step {
    let driver = machine.driver(wishes);
    let mut graphics = step(Vec::new());
    graphics.without = Some(t(NO_DRIVER, &[]));
    if driver.packages().is_empty() {
        return graphics;
    }
    graphics.work.push(Work::KeepPackages);
    graphics.work.push(Work::Write {
        path: inside(POOL_LIST),
        mode: 0o644,
        text: commands::pool_source(KEY),
    });
    graphics.work.push(Work::Write {
        path: inside("/usr/sbin/policy-rc.d"),
        mode: 0o755,
        text: STARTS_NOTHING.to_string(),
    });
    if drivers::two_makers(&machine.cards) {
        let power = format!("{}/{}", drivers::MODPROBE, drivers::POWER_FILE);
        graphics
            .work
            .push(write(&power, drivers::POWER.to_string()));
        graphics
            .instead
            .push(remove(drivers::MODPROBE, drivers::POWER_FILE));
    }
    let install = commands::install_driver(&driver.packages(), &machine.release);
    let starts_again = remove("/usr/sbin", "policy-rc.d");
    let source = format!("{}/{}", drivers::SOURCES, drivers::SOURCE);
    graphics.work.extend(run(install));
    graphics.work.push(starts_again.clone());
    graphics.work.push(link(&source, drivers::OURS));
    graphics
        .instead
        .push(remove(drivers::SOURCES, drivers::SOURCE));
    graphics.instead.push(Work::TakePackagesOut);
    graphics.instead.extend(run(commands::close_pool()));
    graphics.instead.push(starts_again);
    graphics
}

fn boot_image(wishes: &Wishes, ids: &Ids, machine: &Machine) -> Step {
    let rebuild = &bootimage::rebuild(Path::new(BOOT), &machine.release);
    let work = vec![
        Work::Run(commands::within(&rebuild.make)),
        Work::BootImage {
            release: machine.release.clone(),
            mapper: MAPPER.to_string(),
            uuid: ids.root.clone(),
            image: rebuild.fresh.to_string_lossy().into_owned(),
            keyboard: texts::keyboard(&wishes.keyboard),
        },
        Work::Run(commands::put_boot_image(rebuild)),
    ];
    step(work)
}

fn boot_loader() -> Step {
    let mut work = vec![
        Work::Set {
            path: inside("/etc/default/grub"),
            line: GRUB_NAME.to_string(),
        },
        write(GRUB_ANSWERS, GRUB_FALLBACK.to_string()),
        Work::Run(commands::keep_fallback(GRUB_ANSWERS)),
        Work::KeepBootOrder,
    ];
    work.extend(run(commands::install_boot_loader()));
    let mut loader = step(work);
    loader.undo = vec![Work::PutBootOrderBack];
    loader
}

fn restore_point() -> Step {
    let take = commands::take_restore_point(&t("Fresh install", &[]));
    let mut point = step(run(vec![take]));
    point.without = Some(t(NO_POINT, &[]));
    point
}

fn log() -> Step {
    let folder = LOG.to_string();
    let mut log = step(vec![Work::KeepLog { folder }]);
    log.without = Some(t(NO_LOG, &[]));
    log
}

fn mark_of_the_key() -> [Work; 2] {
    let mark = format!("{}/{}", confirm::FOLDER, confirm::MARK);
    [
        Work::Run(commands::make_folder(confirm::FOLDER)),
        write(&mark, String::new()),
    ]
}

fn closing(wishes: &Wishes, disk: &Device, ids: &Ids) -> Step {
    let mut work = Vec::new();
    if wishes.key {
        work.extend(mark_of_the_key());
    }
    work.extend(run(vec![
        commands::write_out(),
        commands::unmount_system(),
        commands::close_disk(),
    ]));
    work.push(Work::Name {
        disk: Same::of(disk),
        root: ids.root.clone(),
        run: commands::finish(disk),
    });
    step(work)
}

pub fn whole(wishes: &Wishes, disk: &Device, holds: &Holds, ids: &Ids, machine: &Machine) -> Plan {
    let mut steps = vec![
        let_go(disk, holds),
        partitions(disk, ids),
        encryption(ids, wishes),
        system(ids),
        step(run(vec![commands::copy()])),
        tables(ids),
        identity(machine),
        account(wishes, machine),
        words(wishes, machine),
        graphics(wishes, machine),
        boot_image(wishes, ids, machine),
        boot_loader(),
        restore_point(),
        log(),
        closing(wishes, disk, ids),
    ];
    for (at, (step, title)) in steps.iter_mut().zip(titles()).enumerate() {
        step.number = at + 1;
        step.title = title;
    }
    Plan {
        ids: ids.clone(),
        steps,
    }
}
