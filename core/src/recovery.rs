use std::sync::OnceLock;

use regex::Regex;

const CHARACTERS: &str = "cbdefghijklnrtuv";
const GROUP: usize = 8;
const GROUPS: usize = 8;
const PER_LINE: usize = 4;
const HIDDEN: &str = "(hidden)";

struct Shapes {
    whole: Regex,
    anywhere: Regex,
}

fn shapes() -> Option<&'static Shapes> {
    static SHAPES: OnceLock<Option<Shapes>> = OnceLock::new();
    SHAPES
        .get_or_init(|| {
            let one = format!("[{CHARACTERS}]{{{GROUP}}}");
            let rest = GROUPS - 1;
            let whole = format!("^{one}(-{one}){{{rest}}}$");
            let broken = format!("{one}(-[ \\t]*(\\r?\\n[ \\t]*)?{one}){{{rest}}}");
            let joined = format!("[{CHARACTERS}]{{{}}}", GROUP * GROUPS);
            Some(Shapes {
                whole: Regex::new(&whole).ok()?,
                anywhere: Regex::new(&format!("{broken}|{joined}")).ok()?,
            })
        })
        .as_ref()
}

fn modhex(byte: u8) -> bool {
    CHARACTERS.as_bytes().contains(&byte)
}

pub fn valid(key: &str) -> bool {
    shapes().is_some_and(|shapes| shapes.whole.is_match(key))
}

pub fn found(output: &str) -> Option<&str> {
    output.split_whitespace().find(|word| valid(word))
}

pub fn lines(key: &str) -> Vec<String> {
    if !valid(key) {
        return vec![key.to_string()];
    }
    let groups: Vec<&str> = key.split('-').collect();
    let (first, second) = groups.split_at(PER_LINE);
    vec![format!("{}-", first.join("-")), second.join("-")]
}

pub fn mentioned(data: &[u8]) -> bool {
    let mut run = 0;
    for &byte in data {
        if modhex(byte) {
            run += 1;
            if run == GROUP * GROUPS {
                return true;
            }
        } else if byte == b'-' && run >= GROUP {
            return true;
        } else {
            run = 0;
        }
    }
    false
}

pub fn hidden(text: &str) -> String {
    if !mentioned(text.as_bytes()) {
        return text.to_string();
    }
    match shapes() {
        Some(shapes) => shapes.anywhere.replace_all(text, HIDDEN).into_owned(),
        None => HIDDEN.to_string(),
    }
}
