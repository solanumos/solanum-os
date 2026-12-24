use std::io::Read;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use solanum_common::words::t;

use crate::answers::Answers;
use crate::report::{LONGEST, read, unread};

const ANSWER: &str = "answer";

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Request {
    pub typed: String,
    #[serde(flatten)]
    pub answers: Answers,
}

#[derive(Deserialize)]
struct Said {
    kind: String,
    text: String,
}

pub fn line(mut from: impl Read) -> Result<Vec<u8>, String> {
    let mut line = Vec::new();
    let mut byte = [0u8];
    loop {
        match from.read(&mut byte) {
            Ok(0) => break,
            Ok(_) if byte[0] == b'\n' => break,
            Ok(_) if line.len() as u64 == LONGEST => {
                return Err(unread(&t("it's over %d bytes", &[&LONGEST])));
            }
            Ok(_) => line.push(byte[0]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(unread(&error)),
        }
    }
    Ok(line)
}

pub fn written(answers: &Answers, typed: &str) -> String {
    let mut request = json!(answers.wishes);
    request["password"] = answers.password.as_str().into();
    request["secret"] = answers.secret.as_str().into();
    request["typed"] = typed.into();
    request.to_string()
}

pub fn parse<T: DeserializeOwned>(line: &[u8]) -> Result<T, String> {
    match serde_json::from_slice::<Said>(line) {
        Ok(said) if said.kind == ANSWER => read(said.text.as_bytes()),
        _ => read(line),
    }
}
