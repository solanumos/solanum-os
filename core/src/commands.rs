use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::path::Path;

use serde::Serialize;
use solanum_common::words::t;

use crate::answers::Answers;
use crate::bootimage::Rebuild;
use crate::disks::{Device, ROOT_NAME, Stick, UNFINISHED};
use crate::drivers::MODULE;
use crate::holds::Holds;
use crate::keymap;
use crate::layout::{Ids, MAPPER, VOLUMES, Volume, partition};
use crate::live::{IMAGE, POOL, SIGNED, SUM};
use crate::luks::{self, Input};

pub const TARGET: &str = "/target";
pub const POOL_LIST: &str = "/run/solanum-pool.list";
const RUN: &str = "/run";
const DEVICES: &str = "/run/udev";
const LOCKS: &str = "/run/lock";
const POOL_PLACE: &str = "/mnt";
const BOUND: [&str; 4] = ["/dev", "/dev/pts", "/proc", "/sys"];
const EFIVARS: &str = "/sys/firmware/efi/efivars";
const NO_VARIABLES: &str = "The new system can't reach the firmware's boot menu. If the computer starts something else, pick this disk in that menu";
const NO_ENTRY: &str = "The firmware's boot menu didn't take a new entry. If the computer starts something else, pick this disk in that menu";
const FALLBACK_STAYS: &str =
    "Updates of GRUB won't reach the disk's fallback path, which some computers start from";
const ORDER_STAYS: &str =
    "The firmware's boot order couldn't go back to %s, so the next start may stop at GRUB";
pub const DRIVER_STAYS: &str = "Parts of NVIDIA's driver couldn't be taken out again, so the screen may start in a simple mode";
const CHECKS: &str = "Checking the system on the stick, which can take a few minutes";
const DAMAGED: &str = "The copy of SolanumOS on this stick is damaged or can't be read. Write the ISO to a stick again, and install from that one";
const STILL_USED: &str = "Something still uses the new system, so it closes once that ends";
const STAYS_OPEN: &str = "The encrypted disk stays open until the restart";
pub const NAME_STAYS: &str = "The new partition keeps the name solanum-unfinished, so the installer would take this for an install that stopped partway";
const SHOWN: &str = "NAME,SIZE,TYPE,FSTYPE,LABEL,PARTLABEL,MOUNTPOINTS,MODEL,TRAN,RM,RO";
const JOURNAL_LINES: &str = "--lines=50000";
const ERASES: &str = "wipefs";
pub const MAKES_KEYMAPS: &str = "ckbcomp";
const LISTED: &str = "--showformat=${db:Status-Status} ${binary:Package}\\n";
const NOT_THERE: [&str; 2] = ["not-installed", "config-files"];
const NO_CERTIFICATE: &str = "The computer has no certificate of its own yet. sudo make-ssl-cert generate-default-snakeoil makes it";
const ARCHIVES_STAY: &str =
    "What apt downloaded couldn't be deleted, so it takes some room in /var/cache/apt";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Secret {
    DiskPassword,
    RecoveryKey,
    Login,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Gone {
    Mount(String),
    Device(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Command {
    pub program: String,
    pub args: Vec<String>,
    pub input: Option<Secret>,
    pub shows_key: bool,
    pub counts: bool,
    pub tells: Option<String>,
    pub may_fail: Option<String>,
    pub fails_as: Option<String>,
    pub fine_once_gone: Option<Gone>,
    pub otherwise: Option<Box<Fallback>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fallback {
    pub words: String,
    pub run: Command,
}

fn command(program: &str, args: &[&str]) -> Command {
    Command {
        program: program.to_string(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        ..Command::default()
    }
}

fn inside(program: &str, args: &[&str]) -> Command {
    let mut all = vec![TARGET, program];
    all.extend(args);
    command("chroot", &all)
}

fn opened() -> String {
    format!("/dev/mapper/{MAPPER}")
}

fn at(place: &str) -> String {
    match place {
        "/" => TARGET.to_string(),
        place => format!("{TARGET}{place}"),
    }
}

impl Secret {
    pub fn input(self, answers: &Answers, key: &str) -> Result<Vec<u8>, String> {
        match self {
            Secret::DiskPassword => luks::one_line(&answers.password),
            Secret::RecoveryKey => luks::one_line(key),
            Secret::Login => {
                let mut line = format!("{}:", answers.wishes.user).into_bytes();
                line.extend(luks::one_line(&answers.secret)?);
                line.push(b'\n');
                Ok(line)
            }
        }
    }
}

impl From<luks::Command> for Command {
    fn from(from: luks::Command) -> Command {
        let secret = from.input != Input::Nothing;
        Command {
            program: from.program.to_string(),
            args: from.args,
            input: secret.then_some(Secret::DiskPassword),
            ..Command::default()
        }
    }
}

impl Command {
    pub fn runs(&self) -> &str {
        if self.program != "chroot" {
            return &self.program;
        }
        let mut inside = self.args.iter().skip(1).map(String::as_str);
        let program = inside.find(|arg| *arg != "env" && !arg.contains('='));
        program.unwrap_or(&self.program)
    }

    pub fn erases(&self) -> bool {
        self.program == ERASES
    }

    fn may_fail(mut self, words: &str) -> Command {
        self.may_fail = Some(t(words, &[]));
        self
    }

    fn unless_gone(mut self, gone: Gone) -> Command {
        self.fine_once_gone = Some(gone);
        self
    }

    fn or(mut self, words: &str, run: Command) -> Command {
        let words = t(words, &[]);
        self.otherwise = Some(Box::new(Fallback { words, run }));
        self
    }
}

fn quoted(arg: &str) -> String {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || "/-_.,:=+@~".contains(letter);
    match !arg.is_empty() && arg.chars().all(plain) {
        true => arg.to_string(),
        false => format!("'{}'", arg.replace('\'', "'\\''")),
    }
}

impl fmt::Display for Command {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(&self.program)?;
        for arg in &self.args {
            write!(formatter, " {}", quoted(arg))?;
        }
        Ok(())
    }
}

fn unmount(place: &str) -> Command {
    command("umount", &["--recursive", place]).unless_gone(Gone::Mount(place.to_string()))
}

fn close(name: &str) -> Command {
    let device = Gone::Device(format!("/dev/mapper/{name}"));
    Command::from(luks::close(name)).unless_gone(device)
}

fn make_folders(places: &[&str]) -> Command {
    let mut args = vec!["--parents".to_string()];
    args.extend(places.iter().map(|place| at(place)));
    command(
        "mkdir",
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

pub fn make_folder(place: &str) -> Command {
    make_folders(&[place])
}

pub fn let_go(disk: &Device, holds: &Holds) -> Vec<(Gone, Command)> {
    let places = holds.places(&disk.kname).into_iter();
    let mut all: Vec<(Gone, Command)> = places
        .map(|place| (Gone::Mount(place.clone()), command("umount", &[&place])))
        .collect();
    let mut seen = HashSet::new();
    for each in disk.deepest_first() {
        if !seen.insert(each.path.as_str()) {
            continue;
        }
        let held = Gone::Device(each.path.clone());
        if each.swaps() {
            all.push((held.clone(), command("swapoff", &[&each.path])));
        }
        match each.kind.as_str() {
            "lvm" => {
                let off = command("lvchange", &["--activate", "n", &each.path]);
                all.push((held, off));
            }
            "crypt" => all.push((held, close(each.mapped()))),
            _ => {}
        }
    }
    all
}

pub fn check_image() -> Command {
    let mut check = command("sha256sum", &["--check", "--quiet", SUM]);
    check.tells = Some(t(CHECKS, &[]));
    check.fails_as = Some(t(DAMAGED, &[]));
    check
}

pub fn settle() -> Command {
    command("udevadm", &["settle"])
}

pub fn wipe(disk: &Device) -> Command {
    let mut args = vec!["--all"];
    let old = disk
        .partitions()
        .into_iter()
        .filter(|each| !each.extended());
    args.extend(old.map(|each| each.path.as_str()));
    args.push(&disk.path);
    command(ERASES, &args)
}

pub fn divide(disk: &Device, ids: &Ids) -> Vec<Command> {
    let names = [
        format!("--partition-guid=1:{}", ids.efi),
        format!("--partition-guid=2:{}", ids.boot),
        format!("--partition-guid=3:{}", ids.root),
        format!("--change-name=3:{UNFINISHED}"),
    ];
    let make = [
        "--new=1:0:+1G",
        "--typecode=1:ef00",
        &names[0],
        "--change-name=1:EFI",
        "--new=2:0:+1G",
        "--typecode=2:8300",
        &names[1],
        "--change-name=2:boot",
        "--new=3:0:0",
        "--typecode=3:8309",
        &names[2],
        &names[3],
        &disk.path,
    ];
    let made = [&ids.efi, &ids.boot, &ids.root].map(|id| partition(id));
    let wait = [
        "wait",
        "--settle",
        "--timeout=60",
        &made[0],
        &made[1],
        &made[2],
    ];
    vec![
        command("sgdisk", &["--zap-all", &disk.path]),
        command("sgdisk", &make),
        command("partprobe", &[&disk.path]),
        command("udevadm", &wait),
    ]
}

pub fn start_partitions(ids: &Ids) -> Vec<Command> {
    let (efi, boot) = (partition(&ids.efi), partition(&ids.boot));
    let fat = ["-F", "32", "-n", "EFI", "-i", &ids.fat(), &efi];
    let ext4 = ["-F", "-q", "-L", "boot", "-U", &ids.boot, &boot];
    vec![command("mkfs.vfat", &fat), command("mkfs.ext4", &ext4)]
}

pub fn encrypt(ids: &Ids, key: bool) -> Vec<Command> {
    let root = partition(&ids.root);
    let mut all = vec![Command::from(luks::format(&root, &ids.root))];
    if key {
        let mut make = Command::from(luks::add_recovery(&root));
        make.shows_key = true;
        let mut prove = Command::from(luks::test(&root));
        prove.input = Some(Secret::RecoveryKey);
        all.extend([make, prove]);
    }
    all.push(Command::from(luks::open(&root, MAPPER)));
    all
}

fn mount_volume(name: &str, place: &str) -> Command {
    command("mount", &["--options", name, &opened(), &at(place)])
}

pub fn make_system(ids: &Ids) -> Vec<Command> {
    let make = [
        "--force",
        "--quiet",
        "--label",
        ROOT_NAME,
        "--uuid",
        &ids.system,
        &opened(),
    ];
    let mut all = vec![
        command("mkfs.btrfs", &make),
        make_folders(&["/"]),
        mount_volume("subvolid=5", "/"),
    ];
    for volume in &VOLUMES {
        let place = format!("{TARGET}/{}", volume.name);
        all.push(command("btrfs", &["subvolume", "create", &place]));
    }
    all.push(command("umount", &[TARGET]));
    all
}

pub fn mount_system(ids: &Ids) -> Vec<Command> {
    let (root, others) = (VOLUMES[0], &VOLUMES[1..]);
    let mut places: Vec<&str> = others.iter().map(|volume| volume.place).collect();
    places.push("/boot");
    let mut all = vec![
        mount_volume(&root.mounting(), root.place),
        make_folders(&places),
    ];
    let mount = |volume: &Volume| mount_volume(&volume.mounting(), volume.place);
    all.extend(others.iter().map(mount));
    all.push(command("mount", &[&partition(&ids.boot), &at("/boot")]));
    all.push(make_folders(&["/boot/efi"]));
    all.push(command("mount", &[&partition(&ids.efi), &at("/boot/efi")]));
    all
}

pub fn open_again(root: &str) -> Command {
    let mut open = Command::from(luks::open(root, MAPPER));
    open.input = Some(Secret::RecoveryKey);
    open
}

pub fn mount_again() -> [Command; 2] {
    let root = VOLUMES[0];
    [
        make_folders(&["/"]),
        mount_volume(&root.mounting(), root.place),
    ]
}

pub fn copy() -> Command {
    let args = ["-force", "-quiet", "-percentage", "-dest", TARGET, IMAGE];
    let mut copy = command("unsquashfs", &args);
    copy.counts = true;
    copy
}

fn bind(from: &str, to: &str) -> Command {
    command("mount", &["--bind", "--make-private", from, &at(to)])
}

pub fn enter() -> Vec<Command> {
    let own = [
        "--types",
        "tmpfs",
        "--options",
        "mode=755",
        "tmpfs",
        &at(RUN),
    ];
    let mut all = vec![make_folders(&["/dev", "/proc", "/sys", RUN, POOL_PLACE])];
    all.extend(BOUND.iter().map(|place| bind(place, place)));
    all.push(bind(EFIVARS, EFIVARS).may_fail(NO_VARIABLES));
    all.push(command("mount", &own));
    all.push(make_folders(&[DEVICES, LOCKS]));
    all.push(bind(DEVICES, DEVICES));
    all
}

pub fn new_machine_id() -> Command {
    let root = format!("--root={TARGET}");
    command("systemd-machine-id-setup", &[&root])
}

pub fn new_host_keys() -> Command {
    inside("ssh-keygen", &["-A"])
}

pub fn new_certificate() -> Command {
    let args = ["generate-default-snakeoil", "--force-overwrite"];
    inside("make-ssl-cert", &args).may_fail(NO_CERTIFICATE)
}

pub fn make_account(user: &str, name: &str, groups: &[String]) -> Vec<Command> {
    let groups = groups.join(",");
    let mut args = vec!["--create-home", "--shell", "/bin/bash", "--comment", name];
    if !groups.is_empty() {
        args.extend(["--groups", &groups]);
    }
    args.push(user);
    let mut password = inside("chpasswd", &[]);
    password.input = Some(Secret::Login);
    vec![
        inside("useradd", &args),
        password,
        inside("usermod", &["--lock", "root"]),
    ]
}

pub fn make_languages() -> Command {
    inside("locale-gen", &[])
}

pub fn make_keymap(keyboard: &str) -> Command {
    let make = keymap::make(keyboard);
    let args: Vec<&str> = make.args.iter().map(String::as_str).collect();
    command(make.program, &args)
}

pub fn save_keymap() -> Command {
    inside("setupcon", &["--save-only"])
}

fn apt(args: &[&str]) -> Command {
    let list = format!("--option=Dir::Etc::SourceList={POOL_LIST}");
    let mut all = vec![
        "DEBIAN_FRONTEND=noninteractive",
        "apt-get",
        &list,
        "--option=Dir::Etc::SourceParts=/dev/null",
        "--option=Dir::Etc::Preferences=/dev/null",
        "--option=Dir::Etc::PreferencesParts=/dev/null",
    ];
    all.extend(args);
    inside("env", &all)
}

pub fn pool_source(key: &str) -> String {
    format!("deb [signed-by={key}] file:{POOL_PLACE} pool main\n")
}

pub fn install_driver(packages: &[&str], release: &str) -> Vec<Command> {
    let install = [&["--yes", "--no-remove", "install"], packages].concat();
    let release = format!("--set-version={release}");
    vec![
        bind(POOL, POOL_PLACE),
        apt(&["update"]),
        apt(&install),
        inside("modinfo", &[&release, MODULE]),
        unmount(&at(POOL_PLACE)),
        delete_archives(),
    ]
}

fn delete_archives() -> Command {
    apt(&["clean"]).may_fail(ARCHIVES_STAY)
}

pub fn close_pool() -> Vec<Command> {
    vec![unmount(&at(POOL_PLACE)), delete_archives()]
}

pub fn packages_now() -> Command {
    inside("dpkg-query", &["--show", LISTED])
}

pub fn packages(listing: &str) -> BTreeSet<String> {
    let letter = |letter: char| {
        letter.is_ascii_lowercase() || letter.is_ascii_digit() || "+-.:".contains(letter)
    };
    let there = |line: &str| {
        let (state, name) = line.split_once(' ')?;
        let named = name.starts_with(|first: char| first.is_ascii_alphanumeric());
        let fits = named && name.chars().all(letter) && !NOT_THERE.contains(&state);
        fits.then(|| name.to_string())
    };
    listing.lines().filter_map(there).collect()
}

pub fn take_out(packages: &[&str]) -> Command {
    let mut args = vec!["--yes", "--fix-broken", "purge"];
    args.extend(packages);
    apt(&args).may_fail(DRIVER_STAYS)
}

pub fn within(command: &luks::Command) -> Command {
    let args: Vec<&str> = command.args.iter().map(String::as_str).collect();
    inside(command.program, &args)
}

pub fn put_boot_image(rebuild: &Rebuild) -> Command {
    let place = |path: &Path| at(&path.to_string_lossy());
    command(
        "mv",
        &["--force", &place(&rebuild.fresh), &place(&rebuild.image)],
    )
}

pub fn keep_fallback(answers: &str) -> Command {
    inside("debconf-set-selections", &[answers]).may_fail(FALLBACK_STAYS)
}

pub fn install_boot_loader() -> Vec<Command> {
    let args = [
        "--target=x86_64-efi",
        "--efi-directory=/boot/efi",
        "--bootloader-id=debian",
        "--recheck",
        "--no-uefi-secure-boot",
        "--force-extra-removable",
    ];
    let mut quiet = args.to_vec();
    quiet.push("--no-nvram");
    vec![
        inside("grub-install", &args).or(NO_ENTRY, inside("grub-install", &quiet)),
        inside("update-grub", &[]),
    ]
}

pub fn read_boot_order() -> Command {
    command("efibootmgr", &[])
}

pub fn boot_order(listing: &str) -> Option<String> {
    let mut lines = listing.lines();
    let order = lines.find_map(|line| line.strip_prefix("BootOrder: "))?;
    Some(order.trim().to_string())
}

pub fn put_boot_order_back(order: &str) -> Option<Command> {
    let entry =
        |entry: &str| entry.len() == 4 && entry.chars().all(|digit| digit.is_ascii_hexdigit());
    let whole = order.split(',').all(entry);
    whole.then(|| {
        let mut back = command("efibootmgr", &["--bootorder", order]);
        back.may_fail = Some(t(ORDER_STAYS, &[&order]));
        back
    })
}

pub fn take_restore_point(words: &str) -> Command {
    inside("/usr/lib/solanum/restore-helper", &["setup", words])
}

pub fn write_out() -> Command {
    command("sync", &[])
}

pub fn unmount_system() -> Command {
    let lazy = command("umount", &["--recursive", "--lazy", TARGET]);
    unmount(TARGET).or(STILL_USED, lazy)
}

pub fn close_disk() -> Command {
    close(MAPPER).may_fail(STAYS_OPEN)
}

pub fn mount_stick(stick: &Stick, place: &str) -> Command {
    let system = match stick.system.as_str() {
        "ntfs" => "ntfs3",
        system => system,
    };
    let safely = "nosuid,nodev,noexec,nosymfollow";
    let args = ["--types", system, "--options", safely, &stick.path, place];
    command("mount", &args)
}

pub fn unmount_stick(place: &str) -> Command {
    command("umount", &[place])
}

pub fn time_now() -> Command {
    command("date", &["--iso-8601=seconds"])
}

pub fn signature() -> Command {
    command("gpgv", &["--status-fd=1", "--keyring=/dev/null", SIGNED])
}

pub fn signed_at(status: &str) -> Option<u64> {
    let mut lines = status.lines();
    let said = lines.find_map(|line| line.strip_prefix("[GNUPG:] ERRSIG "))?;
    said.split(' ').nth(4)?.parse().ok()
}

pub fn set_clock(to: u64) -> Command {
    command("date", &[&format!("--set=@{to}")])
}

pub fn disks_now() -> Command {
    command("lsblk", &["--output", SHOWN])
}

pub fn cards_now() -> Command {
    command("lspci", &["-nn"])
}

pub fn journal(kernel: bool) -> Command {
    let mut args = vec!["--boot", "--no-pager", "--no-hostname", JOURNAL_LINES];
    args.push(match kernel {
        true => "--dmesg",
        false => "--output=short-iso",
    });
    command("journalctl", &args)
}

pub fn finish(disk: &Device) -> Command {
    let name = format!("--change-name=3:{ROOT_NAME}");
    command("sgdisk", &[&name, &disk.path]).may_fail(NAME_STAYS)
}
