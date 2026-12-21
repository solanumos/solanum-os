use solanum_common::words::t;

use crate::bootimage::TPM_OPTION;
use crate::luks::{Command, Input};

pub const CREDENTIAL: &str = "cryptenroll.new-tpm2-pin";
const OPTION: &str = "tpm2-device=";
const SHORTEST: usize = 6;

pub fn enrol(device: &str) -> Command {
    let args = [
        "--unlock-key-file=/dev/stdin",
        "--tpm2-device=auto",
        "--tpm2-with-pin=yes",
        "--tpm2-pcrs=7",
        device,
    ];
    Command {
        program: "systemd-cryptenroll",
        args: args.map(str::to_string).to_vec(),
        input: Input::Secret,
    }
}

pub fn pin_fault(pin: &str) -> Option<String> {
    if pin.chars().count() < SHORTEST {
        let short = "The PIN needs at least %d characters. They can be letters, not only digits";
        return Some(t(short, &[&SHORTEST]));
    }
    let typable = pin.chars().all(|letter| (' '..='~').contains(&letter));
    (!typable).then(|| {
        let only =
            "Only English letters, digits and signs: the prompt at the start may misread others";
        t(only, &[])
    })
}

fn options(line: &str) -> Option<(&str, Vec<&str>)> {
    let fields: Vec<&str> = line.split_whitespace().collect();
    (fields.len() > 1).then(|| (fields[0], fields))
}

pub fn unlocks(crypttab: &str, mapper: &str) -> bool {
    crypttab
        .lines()
        .filter_map(options)
        .filter(|(name, _)| *name == mapper)
        .any(|(_, fields)| {
            let set = fields.get(3).copied().unwrap_or_default();
            set.split(',').any(|option| option.starts_with(OPTION))
        })
}

fn changed(fields: &[&str], on: bool) -> String {
    let set = fields.get(3).copied().unwrap_or_default();
    let mut kept: Vec<&str> = set
        .split(',')
        .filter(|option| !option.is_empty() && !option.starts_with(OPTION))
        .collect();
    if on {
        kept.push(TPM_OPTION);
    }
    let key = fields.get(2).copied().unwrap_or("none");
    let mut line = vec![fields[0].to_string(), fields[1].to_string()];
    if fields.len() > 2 || !kept.is_empty() {
        line.push(key.to_string());
    }
    if !kept.is_empty() {
        line.push(kept.join(","));
    }
    line.extend(fields.iter().skip(4).map(|field| field.to_string()));
    line.join(" ")
}

pub fn crypttab(text: &str, mapper: &str, on: bool) -> Option<String> {
    let mut found = false;
    let mut made = String::with_capacity(text.len() + TPM_OPTION.len() + 1);
    for line in text.split_inclusive('\n') {
        let ours = options(line).filter(|(name, _)| *name == mapper);
        let Some((_, fields)) = ours else {
            made.push_str(line);
            continue;
        };
        found = true;
        made.push_str(&changed(&fields, on));
        if line.ends_with('\n') {
            made.push('\n');
        }
    }
    found.then_some(made)
}
