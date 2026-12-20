use std::env;
use std::io;

use solanum_common::paths;
use solanum_common::run::{Limit, Output};
use solanum_common::words::t;

const SLOW: u64 = 60;

fn ran(limit: u64, program: &str, args: &[&str]) -> io::Result<Output> {
    Limit::secs(limit).english().capture(program, args)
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
