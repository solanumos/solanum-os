use crate::keyboards::MOST;

const SWITCH: &str = "grp:alt_shift_toggle";
const ENGLISH: &str = "us";
const LAYOUT: &str = "XKBLAYOUT";
const OTHER_LETTERS: [&str; 38] = [
    "af", "am", "ara", "bd", "bg", "brai", "bt", "by", "eg", "et", "ge", "gn", "gr", "il", "in",
    "iq", "ir", "kg", "kh", "kz", "la", "lk", "ma", "mk", "mm", "mn", "mv", "my", "np", "pk", "rs",
    "ru", "sy", "th", "tj", "tz", "ua", "uz",
];

fn typable(id: &str) -> Vec<&str> {
    let mut layouts: Vec<&str> = id.split(',').collect();
    if OTHER_LETTERS.contains(&layouts[0]) {
        layouts.retain(|layout| *layout != ENGLISH);
        layouts.insert(0, ENGLISH);
        layouts.truncate(MOST);
    }
    layouts
}

pub fn keyboard(id: &str) -> String {
    let layouts = typable(id);
    let variants = ",".repeat(layouts.len() - 1);
    let options = match layouts.len() {
        1 => "",
        _ => SWITCH,
    };
    let lines = [
        ("XKBMODEL", "pc105"),
        (LAYOUT, &layouts.join(",")),
        ("XKBVARIANT", &variants),
        ("XKBOPTIONS", options),
        ("BACKSPACE", "guess"),
    ];
    let line = |(key, value): (&str, &str)| format!("{key}=\"{value}\"\n");
    lines.into_iter().map(line).collect()
}

pub fn value<'a>(text: &'a str, key: &str) -> &'a str {
    let given = |line: &'a str| line.strip_prefix(key)?.strip_prefix('=');
    let found = text.lines().rev().find_map(given).unwrap_or_default();
    found.trim().trim_matches(['"', '\''])
}

pub fn layouts(keyboard: &str) -> Vec<&str> {
    let all = value(keyboard, LAYOUT).split(',');
    all.filter(|layout| !layout.is_empty()).collect()
}

pub fn hosts(host: &str) -> String {
    [
        "127.0.0.1\tlocalhost".to_string(),
        format!("127.0.1.1\t{host}"),
        "::1\t\tlocalhost ip6-localhost ip6-loopback".to_string(),
        "ff02::1\t\tip6-allnodes".to_string(),
        "ff02::2\t\tip6-allrouters".to_string(),
        String::new(),
    ]
    .join("\n")
}

fn active(line: &str) -> &str {
    line.trim().trim_start_matches('#').trim()
}

pub fn languages(locale_gen: &str) -> Vec<String> {
    let on = |line: &&str| !line.is_empty() && !line.starts_with('#');
    let lines = locale_gen.lines().map(str::trim).filter(on);
    lines.map(str::to_string).collect()
}

pub fn with_language(locale_gen: &str, line: &str) -> String {
    let mut found = false;
    let mut lines = Vec::new();
    for each in locale_gen.lines() {
        match active(each) == line {
            true if found => {}
            true => {
                found = true;
                lines.push(line);
            }
            false => lines.push(each),
        }
    }
    if !found {
        lines.push(line);
    }
    lines.join("\n") + "\n"
}

pub fn with_setting(text: &str, line: &str) -> String {
    let start = &line[..line.find('=').map_or(line.len(), |at| at + 1)];
    let mut lines: Vec<&str> = Vec::new();
    let mut found = false;
    for each in text.lines() {
        match each.trim_start().starts_with(start) {
            true if found => {}
            true => {
                found = true;
                lines.push(line);
            }
            false => lines.push(each),
        }
    }
    if !found {
        lines.push(line);
    }
    lines.join("\n") + "\n"
}
