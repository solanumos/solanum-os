use serde_json::{Value, json};
use solanum_common::words::t;

use crate::look::{self, Keys};
use crate::places::Places;
use crate::root::{self, Absent, Root};
use crate::{tpm, unlock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub root: Result<Root, Absent>,
    pub keys: Option<Keys>,
    pub tpm: bool,
    pub missing: Option<String>,
}

pub fn read(places: &Places) -> State {
    let root = root::find(places);
    let keys = root.as_ref().ok().and_then(|root| look::keys(places, root));
    let crypttab = root::crypttab(places).unwrap_or_default();
    let listed = |root: &Root| root::listed(places, &crypttab, root).ok();
    let next = root.as_ref().ok().and_then(listed);
    let named = next
        .as_ref()
        .is_some_and(|root| tpm::unlocks(&crypttab, &root.mapper));
    let unnamed = || unlock::unnamed(&crypttab, next.as_ref()?);
    State {
        tpm: named && keys.as_ref().is_none_or(|keys| keys.tpm > 0),
        missing: unlock::missing(places).or_else(unnamed),
        root,
        keys,
    }
}

fn unseen() -> String {
    t(
        "Its keys haven't been looked at yet: solanum-disk key check looks at them",
        &[],
    )
}

impl State {
    fn recovery(&self) -> String {
        match &self.keys {
            None => unseen(),
            Some(keys) if keys.recovery == 0 => t(
                "It has no recovery key: solanum-disk key make makes one",
                &[],
            ),
            Some(_) => t("A recovery key opens it too", &[]),
        }
    }

    fn unlock(&self) -> String {
        match (self.tpm, &self.missing) {
            (true, _) => t(
                "TPM unlock is on: the start asks for your PIN, and the disk password still works",
                &[],
            ),
            (false, None) => t("TPM unlock is off", &[]),
            (false, Some(why)) => t("TPM unlock is off. %s", &[why]),
        }
    }

    pub fn lines(&self) -> Vec<String> {
        match &self.root {
            Err(absent) => vec![absent.to_string()],
            Ok(root) => vec![
                t(
                    "The system is on the encrypted disk %s, opened as %s",
                    &[&root.device, &root.mapper],
                ),
                self.recovery(),
                self.unlock(),
            ],
        }
    }

    pub fn json(&self) -> Value {
        let root = self.root.as_ref().ok();
        let why = self.root.as_ref().err().map(Absent::to_string);
        let has = self.keys.as_ref().is_some_and(|keys| keys.recovery > 0);
        let unseen = root.is_some() && self.keys.is_none();
        let off = match (&why, &self.missing) {
            _ if self.tpm => String::new(),
            (Some(why), _) | (None, Some(why)) => why.clone(),
            (None, None) => String::new(),
        };
        json!({
            "encrypted": root.is_some(),
            "why": why.unwrap_or_default(),
            "device": root.map(|root| &root.device),
            "mapper": root.map(|root| &root.mapper),
            "uuid": root.map(|root| &root.uuid),
            "passwords": self.keys.as_ref().map(|keys| keys.passwords),
            "recovery_key": {"on": has, "why": if unseen { self::unseen() } else { String::new() }},
            "tpm": {"on": self.tpm, "why": off},
        })
    }
}
