use std::env;
use std::io;

use solanum_common::run::{Limit, Output};
use solanum_common::words::t;
use solanum_common::{log, paths};

const UNITS: &str = ".config/systemd/user/";
const ENDS: [&str; 4] = [".service", ".timer", ".path", ".socket"];
const SLOW: u64 = 60;

fn ran(limit: u64, program: &str, args: &[&str]) -> io::Result<Output> {
    Limit::secs(limit).english().capture(program, args)
}

fn systemctl(args: &[&str]) -> bool {
    let all = [&["--user"], args].concat();
    ran(SLOW, "systemctl", &all).is_ok_and(|output| output.ok())
}

fn units(moved: &[String]) -> Vec<String> {
    let unit = |path: &String| {
        let name = path.strip_prefix(UNITS)?;
        let whole = !name.contains('/') && ENDS.iter().any(|end| name.ends_with(end));
        whole.then(|| name.to_string())
    };
    moved.iter().filter_map(unit).collect()
}

pub fn running(moved: &[String]) -> Vec<String> {
    let active = |name: &String| systemctl(&["is-active", "--quiet", name]);
    units(moved).into_iter().filter(active).collect()
}

pub fn tell_systemd(moved: &[String], action: &str, names: &[String]) {
    if units(moved).is_empty() {
        return;
    }
    if !systemctl(&["daemon-reload"]) {
        log::warn("systemctl --user daemon-reload didn't work");
    }
    for name in names {
        if !systemctl(&[action, name]) {
            log::warn(format_args!("systemctl --user {action} {name} didn't work"));
        }
    }
}

fn reload(name: &str) -> Option<String> {
    let path = paths::reload_d().join(name);
    let session = ["WAYLAND_DISPLAY", "SWAYSOCK"]
        .iter()
        .any(|key| env::var_os(key).is_some());
    if !session || !path.is_file() {
        return None;
    }
    let why = match ran(SLOW, &path.to_string_lossy(), &[]) {
        Ok(output) if output.ok() => return None,
        Ok(output) => output.errors().trim().to_string(),
        Err(error) => error.to_string(),
    };
    Some(t("%s follows at your next login: %s", &[&name, &why]))
}

pub fn tools(names: &[String]) -> Vec<String> {
    names.iter().filter_map(|name| reload(name)).collect()
}
