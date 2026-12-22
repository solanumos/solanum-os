use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;
use solanum_common::words::t;

use crate::bootimage::plain;

pub const WORD: &str = "[a-z0-9][A-Za-z0-9_.-]*(?:=[A-Za-z0-9_.,:=/+@-]*)?";
pub const SPLASH: &str = "splash";
pub const NO_SPLASH: &str = "nosplash";
const IGNORES_SERIAL: &str = "plymouth.ignore-serial-consoles";
const CONSOLES_KEYS: &str = "plymouth.use-legacy-input";
const LONGEST: usize = 200;
const DEBUGGER: &str = "kgdb";
const CONSOLE: &str = "console";
const BLACKLISTS: [&str; 2] = ["module_blacklist", "modprobe.blacklist"];

const DISK: &[&str] = &[
    "blkdevparts",
    "boot",
    "bootdev",
    "cryptdevice",
    "cryptkey",
    "cryptopts",
    "dm_mod.create",
    "fstab",
    "luks",
    "luks.*",
    "mount.*",
    "netroot",
    "nfsaddrs",
    "nfsroot",
    "rd.*",
    "rd_*",
    "resume*",
    "ro",
    "root",
    "rootdelay",
    "rootfallback",
    "rootflags",
    "rootfstype",
    "roothash",
    "rootwait",
    "rw",
    "udev.blockdev_read_only",
    "usrhash",
    "veritytab",
];
const FIRST: &[&str] = &[
    "1",
    "2",
    "3",
    "4",
    "5",
    "bootconfig",
    "break",
    "emergency",
    "init",
    "initrd",
    "initrdmem",
    "noinitrd",
    "rdinit",
    "recovery",
    "rescue",
    "s",
    "single",
];
const STOPS: &[&str] = &[
    "enforcing",
    "i8042.nokbd",
    "initcall_blacklist",
    "mem",
    "memmap",
    "nomodule",
    "nousb",
    "sysctl.kernel.modprobe",
    "sysctl.kernel.modules_disabled",
    "usbcore.authorized_default",
    "usbcore.nousb",
];
const SYSTEMD: &str = "systemd.";
const SYSTEMD_TAKEN: &[&str] = &[
    "systemd.log_color",
    "systemd.log_level",
    "systemd.log_location",
    "systemd.log_target",
    "systemd.show_status",
    "systemd.status_unit_format",
];
const PLYMOUTH: &[&str] = &[
    NO_SPLASH,
    "plymouth.enable",
    "plymouth.splash",
    "rhgb",
    SPLASH,
];
const LAYOUT: &[&str] = &["locale.*", "vconsole.*"];
const NVIDIA: &[&str] = &[
    "nvidia.NVreg_PreserveVideoMemoryAllocations",
    "nvidia.NVreg_TemporaryFilePath",
    "nvidia_drm.fbdev",
    "nvidia_drm.modeset",
];
const REFUSED: [(&[&str], &str); 6] = [
    (
        DISK,
        "it chooses the disk or how it's opened, which GRUB and the boot image already do",
    ),
    (
        FIRST,
        "it starts something else in place of the system, or only a part of it",
    ),
    (STOPS, "it can keep this computer from starting"),
    (PLYMOUTH, "solanum-boot splash on or off does that"),
    (
        LAYOUT,
        "Settings sets the keyboard and the language, for the disk password too",
    ),
    (
        NVIDIA,
        "Solanum sets it already, in /etc/modprobe.d/solanum-nvidia.conf",
    ),
];
pub const ALWAYS: [&str; 12] = [
    "atkbd",
    "dm_crypt",
    "dm_mod",
    "hid",
    "hid_generic",
    "i2c_hid",
    "i2c_hid_acpi",
    "i8042",
    "usbcore",
    "usbhid",
    "xhci_hcd",
    "xhci_pci",
];

pub fn shaped(word: &str) -> bool {
    static SHAPE: OnceLock<Option<Regex>> = OnceLock::new();
    let shape = SHAPE.get_or_init(|| Regex::new(&format!("^{WORD}$")).ok());
    word.len() <= LONGEST && shape.as_ref().is_some_and(|shape| shape.is_match(word))
}

fn listed(name: &str, names: &[&str]) -> bool {
    names.iter().any(|each| match each.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => name == *each,
    })
}

fn screen(value: &str) -> bool {
    let number = value.strip_prefix("tty").unwrap_or_default();
    matches!(number.len(), 1 | 2) && number.bytes().all(|byte| byte.is_ascii_digit())
}

fn port(value: &str) -> bool {
    static SHAPE: OnceLock<Option<Regex>> = OnceLock::new();
    let port = r"^ttyS[0-9]{1,2}(?:,[0-9]{3,7}(?:[neo](?:[78]r?)?)?)?$";
    let shape = SHAPE.get_or_init(|| Regex::new(port).ok());
    shape.as_ref().is_some_and(|shape| shape.is_match(value))
}

fn console(word: &str) -> Option<&str> {
    word.strip_prefix(CONSOLE)?.strip_prefix('=')
}

pub fn serial(word: &str) -> bool {
    console(word).is_some_and(port)
}

pub fn seen(words: &[String]) -> bool {
    let mut consoles = words.iter().rev().filter_map(|word| console(word));
    consoles.next().is_none_or(screen)
}

fn why(name: &str, value: &str, needed: &BTreeSet<String>) -> Option<String> {
    if let Some((_, why)) = REFUSED.iter().find(|(names, _)| listed(name, names)) {
        return Some(t(why, &[]));
    }
    let systemd = name.starts_with(SYSTEMD) && !SYSTEMD_TAKEN.contains(&name);
    if systemd || name.contains(DEBUGGER) {
        return Some(t(
            "it can open a shell to anyone, or change what systemd starts",
            &[],
        ));
    }
    if name == CONSOLE && !screen(value) && !port(value) {
        return Some(t(
            "the disk password would be asked for somewhere other than the screen",
            &[],
        ));
    }
    if !BLACKLISTS.contains(&name) {
        return None;
    }
    let names = value.split(',').map(plain);
    let mut found = names.filter(|name| ALWAYS.contains(&name.as_str()) || needed.contains(name));
    found
        .next()
        .map(|module| t("the start needs the module %s", &[&module]))
}

pub fn fault(word: &str, needed: &BTreeSet<String>) -> Option<String> {
    if !shaped(word) {
        let shape = "%s isn't a kernel option: a name in small letters, then perhaps = and a value, with no spaces, quotes or $";
        return Some(t(shape, &[&word]));
    }
    let (name, value) = word.split_once('=').unwrap_or((word, ""));
    let why = why(&plain(name), value, needed)?;
    Some(t("%s isn't taken: %s", &[&word, &why]))
}

pub fn splash(words: &[String]) -> bool {
    let has = |wanted: &[&str]| words.iter().any(|word| wanted.contains(&word.as_str()));
    has(&[SPLASH, "splash=silent", "rhgb"]) && !has(&[NO_SPLASH, "plymouth.enable=0"])
}

pub fn splash_types(words: &[String]) -> bool {
    let has = |wanted: &str| words.iter().any(|word| word == wanted);
    let mut consoles = words.iter().filter_map(|word| console(word));
    splash(words) && (consoles.all(screen) || has(IGNORES_SERIAL)) && !has(CONSOLES_KEYS)
}
