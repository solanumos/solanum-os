use std::env;
use std::io;
use std::path::Path;

use solanum_common::run::{Limit, Output};
use solanum_common::words::t;
use solanum_common::{fs as files, paths};

pub const THEMES: &str = "themes";
pub const DEFAULT: &str = "Solanum Dark";
const THEME: &str = "solanum-theme";
const UNITS: &str = ".config/systemd/user/";
const ENDS: [&str; 4] = [".service", ".timer", ".path", ".socket"];
const SCHEMA: &str = "org.gnome.desktop.interface";
const QUICK: u64 = 10;
const SLOW: u64 = 60;
const SWITCH: u64 = 180;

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

pub fn tell_systemd(moved: &[String], action: &str, names: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    if units(moved).is_empty() {
        return problems;
    }
    if !systemctl(&["daemon-reload"]) {
        problems.push(t(
            "systemd reads your units again at your next login: systemctl --user daemon-reload didn't work",
            &[],
        ));
    }
    let failed = |name: &String| match action {
        "stop" => t(
            "%s keeps running: systemctl --user stop didn't work",
            &[name],
        ),
        _ => t(
            "%s stays stopped: systemctl --user start didn't work",
            &[name],
        ),
    };
    let refused = |name: &&String| !systemctl(&[action, name.as_str()]);
    problems.extend(names.iter().filter(refused).map(failed));
    problems
}

fn listed(text: &str) -> Vec<[String; 3]> {
    let each = |line: &str| {
        let mut words = line.splitn(3, ' ').map(str::to_string);
        Some([words.next()?, words.next()?, words.next()?])
    };
    text.lines().filter_map(each).collect()
}

pub fn settings() -> Result<Vec<[String; 3]>, String> {
    let why = match ran(QUICK, "gsettings", &["list-recursively", SCHEMA]) {
        Ok(output) if output.ok() => return Ok(listed(&output.text())),
        Ok(output) if output.timed_out => t("gsettings took longer than ten seconds", &[]),
        Ok(output) => output.errors().trim().to_string(),
        Err(error) => error.to_string(),
    };
    Err(t(
        "The fonts, the pointer and the text size stay as they are: %s",
        &[&why],
    ))
}

pub fn clear_settings() -> Option<String> {
    let done = ran(QUICK, "gsettings", &["reset-recursively", SCHEMA]);
    let why = match done {
        Ok(output) if output.ok() => return None,
        Ok(output) => output.errors().trim().to_string(),
        Err(error) => error.to_string(),
    };
    Some(t(
        "The fonts, the pointer and the text size stay as they are: %s",
        &[&why],
    ))
}

pub fn give_settings(before: &[[String; 3]]) -> Vec<String> {
    let now = settings().unwrap_or_default();
    let refused = |[schema, key, value]: &&[String; 3]| {
        let done = ran(QUICK, "gsettings", &["set", schema, key, value]);
        !done.is_ok_and(|output| output.ok())
    };
    let failed =
        |[_, key, _]: &[String; 3]| t("%s stays as it is: gsettings didn't put it back", &[key]);
    let changed = before.iter().filter(|each| !now.contains(each));
    changed.filter(refused).map(failed).collect()
}

pub fn theme() -> Result<String, String> {
    let why = match ran(QUICK, THEME, &["current"]) {
        Ok(output) if output.ok() && !output.text().trim().is_empty() => {
            return Ok(output.text().trim().to_string());
        }
        Ok(output) if output.ok() => t("solanum-theme didn't say which theme you have", &[]),
        Ok(output) if output.timed_out => t("solanum-theme took longer than ten seconds", &[]),
        Ok(output) => output.errors().trim().to_string(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => error.to_string(),
    };
    Err(t("The theme stays as it is: %s", &[&why]))
}

fn plain_theme() -> io::Result<()> {
    let link = paths::state().join("theme");
    std::fs::create_dir_all(paths::state())?;
    files::link(&Path::new(paths::SHARE).join("theme"), &link)
}

fn switch(name: &str) -> Result<bool, String> {
    let why = match ran(SWITCH, THEME, &["set", name]) {
        Ok(output) if output.ok() => return Ok(true),
        Ok(output) if output.timed_out => t("solanum-theme took longer than three minutes", &[]),
        Ok(output) => output.errors().trim().to_string(),
        Err(error) if error.kind() == io::ErrorKind::NotFound && name == DEFAULT => {
            return plain_theme()
                .map(|()| false)
                .map_err(|error| t("The theme stays as it is: %s", &[&error]));
        }
        Err(error) => error.to_string(),
    };
    Err(t("The theme stays as it is: %s", &[&why]))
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

pub fn tools(names: &[String], theme: Option<&str>) -> Vec<String> {
    let mut problems = Vec::new();
    let reloaded = match theme.map(switch) {
        Some(Ok(reloaded)) => reloaded,
        Some(Err(why)) => {
            problems.push(why);
            false
        }
        None => false,
    };
    if !reloaded {
        problems.extend(names.iter().filter_map(|name| reload(name)));
    }
    problems
}
