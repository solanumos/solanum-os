use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::commands::{self, Command};
use crate::hands::Hands;
use crate::log::Log;
use crate::request::Request;

const MAKER: &str = "/sys/class/dmi/id";
const MADE: [&str; 7] = [
    "sys_vendor",
    "product_name",
    "product_version",
    "board_name",
    "bios_vendor",
    "bios_version",
    "bios_date",
];
const PROCESSOR: &str = "/proc/cpuinfo";
const MEMORY: &str = "/proc/meminfo";
const CMDLINE: &str = "/proc/cmdline";

fn read_only(hands: &mut dyn Hands, log: &mut Log, command: &Command) -> String {
    log.line(&format!("$ {command}"));
    match hands.run(command, None, &mut |_| {}) {
        Ok(output) => output.text() + &output.errors(),
        Err(why) => why,
    }
}

fn line(hands: &mut dyn Hands, path: &str, start: &str) -> String {
    let text = hands.read(path).unwrap_or_default();
    let found = text.lines().find(|line| line.starts_with(start));
    found.unwrap_or_default().trim().to_string()
}

fn hardware(hands: &mut dyn Hands, log: &mut Log) -> String {
    let mut text = String::new();
    for name in MADE {
        let value = line(hands, &format!("{MAKER}/{name}"), "");
        text.push_str(&format!("{name}: {value}\n"));
    }
    for (path, start) in [
        (PROCESSOR, "model name"),
        (MEMORY, "MemTotal"),
        (CMDLINE, ""),
    ] {
        text.push_str(&format!("{}\n", line(hands, path, start)));
    }
    text.push('\n');
    text + &read_only(hands, log, &commands::cards_now())
}

fn answers(request: &Request) -> String {
    let wishes = &request.answers.wishes;
    let shown = json!({
        "disk": wishes.disk,
        "user": wishes.user,
        "name": wishes.name,
        "host": wishes.host,
        "zone": wishes.zone,
        "keyboard": wishes.keyboard,
        "locale": wishes.locale,
        "recovery_key": wishes.key,
        "free_driver": wishes.free_driver,
    });
    format!("{shown:#}\n")
}

fn clock(hands: &mut dyn Hands, log: &mut Log) {
    let signed = commands::signed_at(&read_only(hands, log, &commands::signature()));
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |since| since.as_secs());
    if let Some(signed) = signed.filter(|signed| now < *signed) {
        log.line("the clock is behind the stick's signature, and apt would refuse that");
        read_only(hands, log, &commands::set_clock(signed));
    }
}

pub fn before(request: &Request, hands: &mut dyn Hands, log: &mut Log) {
    clock(hands, log);
    let now = read_only(hands, log, &commands::time_now());
    log.line(&format!("the install begins at {}", now.trim()));
    log.file("answers.json", &answers(request));
    let hardware = hardware(hands, log);
    log.file("hardware.txt", &hardware);
    let disks = read_only(hands, log, &commands::disks_now());
    log.file("disks-before.txt", &disks);
}

pub fn after(hands: &mut dyn Hands, log: &mut Log) {
    let all = [
        ("disks-after.txt", commands::disks_now()),
        ("journal.txt", commands::journal(false)),
        ("kernel.txt", commands::journal(true)),
    ];
    for (name, command) in all {
        let text = read_only(hands, log, &command);
        log.file(name, &text);
    }
}
