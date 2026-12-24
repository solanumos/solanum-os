use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde::de::IgnoredAny;
use solanum_common::run::Output;
use solanum_common::words::t;

use crate::recovery;

const CRYPTSETUP: &str = "cryptsetup";
const ENROLLER: &str = "systemd-cryptenroll";
const FROM_INPUT: &str = "--key-file=-";
const NO_TOKENS: &str = "--disable-external-tokens";
const WRONG: i32 = 2;
const SLOT: &str = "luks2";
const RECOVERY: &str = "systemd-recovery";
const TPM: &str = "systemd-tpm2";
const NOISE: [&str; 2] = ["Command failed with code", "No usable token is available"];
const OUTCOME: [&str; 2] = ["dracut[F]: Creation of", "dracut[I]: "];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Nothing,
    Secret,
    Pair,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub program: &'static str,
    pub args: Vec<String>,
    pub input: Input,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Password,
    Recovery,
    Tpm { pin: bool },
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub number: u32,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub slots: Vec<Slot>,
    pub settled: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Proof {
    device: String,
    slot: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unproven {
    Wrong,
    Unchecked(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    LastWay,
    NoOther,
    Missing(u32),
    Several,
    Unsettled,
}

#[derive(Deserialize)]
struct Dump {
    keyslots: BTreeMap<String, Area>,
    tokens: BTreeMap<String, Token>,
    digests: BTreeMap<String, Digest>,
    config: Config,
}

#[derive(Deserialize)]
struct Area {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Token {
    #[serde(rename = "type")]
    kind: String,
    keyslots: Vec<String>,
    #[serde(rename = "tpm2-pin", default)]
    pin: bool,
}

#[derive(Deserialize)]
struct Digest {
    keyslots: Vec<String>,
    segments: Vec<String>,
}

#[derive(Deserialize)]
struct Config {
    #[serde(default)]
    requirements: BTreeMap<String, Vec<IgnoredAny>>,
}

fn command(program: &'static str, args: &[&str], input: Input) -> Command {
    Command {
        program,
        args: args.iter().map(|arg| arg.to_string()).collect(),
        input,
    }
}

pub fn format(device: &str, uuid: &str) -> Command {
    let args = [
        "luksFormat",
        "--type",
        "luks2",
        "--batch-mode",
        "--uuid",
        uuid,
        FROM_INPUT,
        device,
    ];
    command(CRYPTSETUP, &args, Input::Secret)
}

pub fn open(device: &str, name: &str) -> Command {
    let args = [
        "open", "--type", "luks2", NO_TOKENS, FROM_INPUT, device, name,
    ];
    command(CRYPTSETUP, &args, Input::Secret)
}

pub fn close(name: &str) -> Command {
    command(CRYPTSETUP, &["close", name], Input::Nothing)
}

pub fn is_luks2(device: &str) -> Command {
    let args = ["isLuks", "--type", "luks2", device];
    command(CRYPTSETUP, &args, Input::Nothing)
}

pub fn dump(device: &str) -> Command {
    let args = ["luksDump", "--dump-json-metadata", device];
    command(CRYPTSETUP, &args, Input::Nothing)
}

pub fn test(device: &str) -> Command {
    let args = [
        "open",
        "--test-passphrase",
        "--verbose",
        "--type",
        "luks2",
        NO_TOKENS,
        FROM_INPUT,
        device,
    ];
    command(CRYPTSETUP, &args, Input::Secret)
}

pub fn add_password(device: &str) -> Command {
    let args = ["luksAddKey", "--type", "luks2", "--batch-mode", device];
    command(CRYPTSETUP, &args, Input::Pair)
}

pub fn add_recovery(device: &str) -> Command {
    let args = ["--unlock-key-file=/dev/stdin", "--recovery-key", device];
    command(ENROLLER, &args, Input::Secret)
}

pub fn copy_header(device: &str, file: &str) -> Command {
    let args = ["luksHeaderBackup", device, "--header-backup-file", file];
    command(CRYPTSETUP, &args, Input::Nothing)
}

pub fn put_header_back(device: &str, file: &str) -> Command {
    let args = [
        "luksHeaderRestore",
        "--batch-mode",
        device,
        "--header-backup-file",
        file,
    ];
    command(CRYPTSETUP, &args, Input::Nothing)
}

pub fn reason(messages: &str) -> String {
    let hidden = recovery::hidden(messages);
    let among = |starts: &[&str], line: &str| starts.iter().any(|words| line.starts_with(words));
    let said = |line: &&str| !line.is_empty() && !among(&NOISE, line);
    let mut lines = hidden.lines().rev().map(str::trim).filter(said).peekable();
    let last = lines.peek().copied().unwrap_or_default();
    let why = lines.find(|line| !among(&OUTCOME, line));
    why.unwrap_or(last).to_string()
}

pub fn proven(device: &str, output: &Output) -> Result<Proof, Unproven> {
    let text = output.text();
    if output.ok() {
        let slot = text.lines().rev().find_map(|line| {
            let line = line.trim().strip_prefix("Key slot ")?;
            line.strip_suffix(" unlocked.")?.parse().ok()
        });
        let silent = || t("%s didn't say which slot it opened", &[&CRYPTSETUP]);
        return slot
            .map(|slot| Proof {
                device: device.to_string(),
                slot,
            })
            .ok_or_else(|| Unproven::Unchecked(silent()));
    }
    if output.code == Some(WRONG) && !output.timed_out {
        return Err(Unproven::Wrong);
    }
    Err(Unproven::Unchecked(reason(&format!(
        "{text}\n{}",
        output.errors()
    ))))
}

pub fn one_line(secret: &str) -> Result<Vec<u8>, String> {
    if secret.is_empty() {
        return Err(t("A password can't be empty", &[]));
    }
    if secret.contains(['\n', '\0']) {
        return Err(t("A password can't have a line break in it", &[]));
    }
    Ok(secret.as_bytes().to_vec())
}

impl Command {
    pub fn fed(&self, secrets: &[&str]) -> Result<Vec<u8>, String> {
        let wanted = match self.input {
            Input::Nothing => 0,
            Input::Secret => 1,
            Input::Pair => 2,
        };
        if secrets.len() != wanted {
            let count = "%s takes %d secrets on its input, not %d";
            return Err(t(count, &[&self.program, &wanted, &secrets.len()]));
        }
        for secret in secrets {
            one_line(secret)?;
        }
        Ok(match secrets {
            [old, new] if old == new => {
                return Err(t("The new password is the one you have", &[]));
            }
            [old, new] => format!("{old}\n{new}\n").into_bytes(),
            _ => secrets.concat().into_bytes(),
        })
    }
}

impl Proof {
    pub fn slot(&self) -> u32 {
        self.slot
    }
}

fn kind(slot: &str, tokens: &BTreeMap<String, Token>) -> Kind {
    let mut held = tokens
        .values()
        .filter(|token| token.keyslots.iter().any(|name| name == slot));
    let Some(token) = held.next() else {
        return Kind::Password;
    };
    let same = held.all(|other| other.kind == token.kind);
    match token.kind.as_str() {
        RECOVERY if same => Kind::Recovery,
        TPM if same => Kind::Tpm { pin: token.pin },
        name => Kind::Other(name.to_string()),
    }
}

impl Header {
    pub fn read(json: &str) -> Result<Header, String> {
        let odd = |why: &dyn fmt::Display| t("The disk's LUKS2 header can't be read: %s", &[why]);
        let dump: Dump = serde_json::from_str(json).map_err(|error| odd(&error))?;
        let opens = |name: &String| {
            dump.digests
                .values()
                .any(|digest| digest.keyslots.contains(name) && !digest.segments.is_empty())
        };
        let mut slots = Vec::new();
        for (name, area) in &dump.keyslots {
            let number = name.parse().map_err(|error| odd(&error))?;
            if area.kind == SLOT && opens(name) {
                let kind = kind(name, &dump.tokens);
                slots.push(Slot { number, kind });
            }
        }
        slots.sort_by_key(|slot| slot.number);
        let settled = dump.config.requirements.values().all(Vec::is_empty);
        Ok(Header { slots, settled })
    }

    fn numbers(&self, wanted: impl Fn(&Kind) -> bool) -> Vec<u32> {
        self.slots
            .iter()
            .filter(|slot| wanted(&slot.kind))
            .map(|slot| slot.number)
            .collect()
    }

    pub fn passwords(&self) -> Vec<u32> {
        self.numbers(|kind| *kind == Kind::Password)
    }

    pub fn recovery(&self) -> Vec<u32> {
        self.numbers(|kind| *kind == Kind::Recovery)
    }

    pub fn tpm(&self) -> Vec<u32> {
        self.numbers(|kind| matches!(kind, Kind::Tpm { .. }))
    }

    pub fn added(&self, before: &Header) -> Vec<u32> {
        let known = |number: &u32| before.slots.iter().any(|slot| slot.number == *number);
        let all = self.numbers(|_| true);
        all.into_iter().filter(|number| !known(number)).collect()
    }

    fn typed(&self, proof: &Proof) -> Option<&Kind> {
        let slot = self.slots.iter().find(|slot| slot.number == proof.slot)?;
        matches!(slot.kind, Kind::Password | Kind::Recovery).then_some(&slot.kind)
    }

    pub fn replaced(&self, proof: &Proof) -> Result<Vec<u32>, Refusal> {
        if !self.settled {
            return Err(Refusal::Unsettled);
        }
        match (self.typed(proof), self.passwords()) {
            (None, _) => Err(Refusal::NoOther),
            (Some(Kind::Password), _) => Ok(vec![proof.slot]),
            (Some(_), passwords) if passwords.len() > 1 => Err(Refusal::Several),
            (Some(_), passwords) => Ok(passwords),
        }
    }

    pub fn wipe(&self, gone: &[u32], proof: &Proof) -> Result<Command, Refusal> {
        if !self.settled {
            return Err(Refusal::Unsettled);
        }
        if gone.contains(&proof.slot) {
            return Err(Refusal::LastWay);
        }
        if gone.is_empty() || self.typed(proof).is_none() {
            return Err(Refusal::NoOther);
        }
        let known = |number: &&u32| self.slots.iter().any(|slot| slot.number == **number);
        if let Some(missing) = gone.iter().find(|number| !known(number)) {
            return Err(Refusal::Missing(*missing));
        }
        let gone: Vec<String> = gone.iter().map(u32::to_string).collect();
        let slots = format!("--wipe-slot={}", gone.join(","));
        Ok(command(ENROLLER, &[&slots, &proof.device], Input::Nothing))
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let words = match self {
            Refusal::LastWay => t(
                "It's the only way in that was shown to open the disk, so it stays",
                &[],
            ),
            Refusal::NoOther => t(
                "Nothing else was shown to open the disk, so nothing is taken away",
                &[],
            ),
            Refusal::Missing(number) => t("The disk has no key slot %d", &[number]),
            Refusal::Several => t(
                "The disk has more than one password, and the recovery key can't tell which one to change",
                &[],
            ),
            Refusal::Unsettled => t(
                "The disk is being encrypted again, or its header asks for something this can't do",
                &[],
            ),
        };
        formatter.write_str(&words)
    }
}
