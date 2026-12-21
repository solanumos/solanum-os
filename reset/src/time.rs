use std::time::{SystemTime, UNIX_EPOCH};

use solanum_common::words::t;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| {
        i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
    })
}

fn local(at: i64) -> libc::tm {
    let time: libc::time_t = at;
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&time, &mut parts) };
    parts
}

pub fn stamp(at: i64) -> String {
    let parts = local(at);
    format!(
        "{:04}-{:02}-{:02}-{:02}{:02}{:02}",
        parts.tm_year + 1900,
        parts.tm_mon + 1,
        parts.tm_mday,
        parts.tm_hour,
        parts.tm_min,
        parts.tm_sec
    )
}

pub fn when(at: i64) -> String {
    let parts = local(at);
    let month = usize::try_from(parts.tm_mon).unwrap_or(0).min(11);
    let day = format!("{} {}", parts.tm_mday, t(MONTHS[month], &[]));
    let clock = format!("{:02}:{:02}", parts.tm_hour, parts.tm_min);
    t("%s at %s", &[&day, &clock])
}
