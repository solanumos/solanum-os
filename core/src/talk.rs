use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread::{self, JoinHandle};

use solanum_common::events::{Event, Kind};
use solanum_common::run::{Limit, Output};
use solanum_common::words::t;

use crate::answers::Wishes;
use crate::confirm::Confirm;
use crate::live::{self, Block};
use crate::report::{Report, read};
use crate::sticks::Save;

pub const PKEXEC: &str = "/usr/bin/pkexec";
pub const PROGRAM: &str = "/usr/lib/solanum/os-install";
const STOP: &[u8] = b"{\"kind\":\"stop\"}\n";
const LONGEST: u64 = 180;
const RESTART: u64 = 60;
const MOST: usize = 16 << 20;
const ERRORS: u64 = 1 << 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    Said(Event),
    Ended(Option<i32>, String),
}

pub struct Talk {
    input: Option<ChildStdin>,
}

fn errors(pipe: impl Read + Send + 'static) -> io::Result<JoinHandle<String>> {
    thread::Builder::new()
        .name("errors".to_string())
        .spawn(move || {
            let mut pipe = pipe;
            let mut text = Vec::new();
            let _ = pipe.by_ref().take(ERRORS).read_to_end(&mut text);
            let _ = io::copy(&mut pipe, &mut io::sink());
            String::from_utf8_lossy(&text).into_owned()
        })
}

fn listen(child: &mut Child, tell: &mut dyn FnMut(Heard)) {
    let Some(pipe) = child.stdout.take() else {
        return;
    };
    let mut lines = BufReader::new(pipe);
    let mut line = Vec::new();
    while lines
        .read_until(b'\n', &mut line)
        .is_ok_and(|count| count > 0)
    {
        let text = String::from_utf8_lossy(&line);
        let event = Event::parse(&text).unwrap_or_else(|| Event::new(Kind::Log, text.trim()));
        tell(Heard::Said(event));
        line.clear();
    }
}

impl Talk {
    pub fn start(
        program: &str,
        args: &[&str],
        request: &str,
        mut tell: impl FnMut(Heard) + Send + 'static,
    ) -> io::Result<Talk> {
        let mut child = Command::new(program)
            .args(args)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take();
        if let Some(pipe) = &mut input {
            let _ = pipe.write_all(format!("{request}\n").as_bytes());
        }
        let said = child.stderr.take().map(errors).transpose()?;
        thread::Builder::new()
            .name("install".to_string())
            .spawn(move || {
                listen(&mut child, &mut tell);
                let code = child.wait().ok().and_then(|status| status.code());
                let said = said.and_then(|said| said.join().ok());
                tell(Heard::Ended(code, blamed(said.unwrap_or_default())));
            })?;
        Ok(Talk { input })
    }

    pub fn install(
        request: &str,
        tell: impl FnMut(Heard) + Send + 'static,
    ) -> Result<Talk, String> {
        Talk::start(PKEXEC, &[PROGRAM, "apply"], request, tell).map_err(|error| cant(&error))
    }

    pub fn stop(&mut self) {
        if let Some(pipe) = &mut self.input {
            let _ = pipe.write_all(STOP);
        }
    }
}

fn blamed(why: String) -> String {
    match live::gone() {
        true => Block::Gone.words(),
        false => why,
    }
}

fn cant(error: &dyn std::fmt::Display) -> String {
    blamed(t("Can't start %s: %s", &[&PROGRAM, error]))
}

fn last(text: &str) -> &str {
    text.trim().lines().last().unwrap_or_default().trim()
}

fn asked(verb: &str, request: &str) -> Result<Output, String> {
    let limit = Limit::secs(LONGEST).most(MOST).feed(request);
    let output = limit.capture(PKEXEC, &[PROGRAM, verb]);
    output.map_err(|error| cant(&error))
}

pub fn look(wishes: &Wishes) -> Result<Report, String> {
    let request = serde_json::to_string(wishes).map_err(|error| cant(&error))?;
    let output = asked("plan", &request)?;
    if output.ok() {
        return read(output.text().trim().as_bytes());
    }
    let errors = output.errors();
    let why = match last(&errors) {
        "" => t("it gave no reason", &[]),
        why => why.to_string(),
    };
    let words = "This computer's disks can't be read: %s";
    Err(blamed(t(words, &[&why])))
}

fn told(output: &Output, otherwise: &str) -> Result<String, String> {
    let text = output.text();
    match Event::parse(last(&text)) {
        Some(event) if event.kind == Kind::Ok && output.ok() => Ok(event.text),
        Some(event) if event.kind == Kind::Fail => Err(event.text),
        _ => {
            let errors = output.errors();
            Err(t(otherwise, &[&last(&errors)]))
        }
    }
}

pub fn answer(output: &Output) -> Result<String, String> {
    told(output, "Nothing was saved: %s")
}

pub fn save(verb: &str, asks: &Save) -> Result<String, String> {
    let request = serde_json::to_string(asks).map_err(|error| cant(&error))?;
    answer(&asked(verb, &request)?)
}

pub fn confirm(asks: &Confirm) -> Result<(), String> {
    let request = serde_json::to_string(asks).map_err(|error| cant(&error))?;
    let output = asked("confirm-key", &request)?;
    told(&output, "The installer couldn't do it: %s").map(drop)
}

pub fn restart(firmware: bool) -> Result<(), String> {
    let args: &[&str] = match firmware {
        true => &["reboot", "--firmware-setup"],
        false => &["reboot"],
    };
    let output = Limit::secs(RESTART).english().capture("systemctl", args);
    let words = "The computer doesn't restart: %s. Hold its power button instead";
    match output {
        Ok(output) if output.ok() => Ok(()),
        Ok(output) => Err(t(words, &[&last(&output.errors())])),
        Err(error) => Err(t(words, &[&error])),
    }
}
