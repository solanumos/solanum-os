use std::io::{self, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use solanum_common::run::Output;

const TICK: Duration = Duration::from_millis(100);
const GRACE: Duration = Duration::from_secs(5);
const DRAIN: Duration = Duration::from_secs(2);
const CHUNK: usize = 1 << 16;
const MOST: usize = 32 << 20;
const ENVIRONMENT: [(&str, &str); 5] = [
    ("PATH", "/usr/sbin:/usr/bin:/sbin:/bin"),
    ("HOME", "/root"),
    ("TERM", "dumb"),
    ("LANG", "C.UTF-8"),
    ("LC_ALL", "C.UTF-8"),
];

struct Piece {
    errors: bool,
    data: Vec<u8>,
}

struct Group(Child);

static RUNNING: AtomicI32 = AtomicI32::new(0);

impl Group {
    fn of(child: Child) -> Group {
        RUNNING.store(child.id() as libc::pid_t, Ordering::SeqCst);
        Group(child)
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            signal(&self.0, libc::SIGKILL);
            let _ = self.0.wait();
        }
        RUNNING.store(0, Ordering::SeqCst);
    }
}

pub fn end_running() {
    let group = RUNNING.swap(0, Ordering::SeqCst);
    if group > 0 {
        unsafe {
            libc::kill(-group, libc::SIGKILL);
            libc::waitpid(group, std::ptr::null_mut(), 0);
        }
    }
}

#[derive(Default)]
struct Lines {
    all: Vec<u8>,
    line: Vec<u8>,
}

impl Lines {
    fn feed(&mut self, data: &[u8], heard: &mut dyn FnMut(&str)) {
        let room = MOST.saturating_sub(self.all.len());
        self.all.extend_from_slice(&data[..data.len().min(room)]);
        for byte in data {
            match byte {
                b'\n' | b'\r' => self.end(heard),
                byte if self.line.len() < MOST => self.line.push(*byte),
                _ => {}
            }
        }
    }

    fn end(&mut self, heard: &mut dyn FnMut(&str)) {
        if !self.line.is_empty() {
            heard(&String::from_utf8_lossy(&self.line));
        }
        self.line.clear();
    }
}

fn listen(mut pipe: impl Read + Send + 'static, errors: bool, to: Sender<Piece>) -> io::Result<()> {
    let listening = thread::Builder::new().name("output".to_string());
    listening.spawn(move || {
        let mut chunk = vec![0u8; CHUNK];
        loop {
            let count = match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            let data = chunk[..count].to_vec();
            if to.send(Piece { errors, data }).is_err() {
                break;
            }
        }
    })?;
    Ok(())
}

fn signal(child: &Child, signal: libc::c_int) {
    let group = child.id() as libc::pid_t;
    unsafe {
        libc::kill(-group, signal);
    }
}

fn started(program: &str, args: &[String], input: Option<Vec<u8>>) -> io::Result<Child> {
    let mut command = Command::new(program);
    let fed = match input {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    };
    command
        .args(args)
        .env_clear()
        .envs(ENVIRONMENT)
        .current_dir("/")
        .process_group(0)
        .stdin(fed)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    if let (Some(mut pipe), Some(input)) = (child.stdin.take(), input) {
        let _ = pipe.write_all(&input);
    }
    Ok(child)
}

fn follow(
    child: &mut Child,
    pieces: &Receiver<Piece>,
    limit: Duration,
    each: &mut dyn FnMut(Piece),
) -> io::Result<(ExitStatus, bool)> {
    let end = Instant::now() + limit;
    let (mut late, mut gone) = (None, None);
    loop {
        match pieces.recv_timeout(TICK) {
            Ok(piece) => {
                each(piece);
                gone = gone.map(|_| Instant::now());
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if gone.is_none() && child.try_wait()?.is_some() {
            gone = Some(now);
        }
        match (gone, late) {
            (Some(at), _) if now > at + DRAIN || now > end + DRAIN => break,
            (None, None) if now > end => {
                signal(child, libc::SIGTERM);
                late = Some(now);
            }
            (None, Some(at)) if now > at + GRACE => signal(child, libc::SIGKILL),
            _ => {}
        }
    }
    Ok((child.wait()?, late.is_some()))
}

pub fn run(
    program: &str,
    args: &[String],
    input: Option<Vec<u8>>,
    limit: Duration,
    heard: &mut dyn FnMut(&str),
) -> io::Result<Output> {
    let mut group = Group::of(started(program, args, input)?);
    let child = &mut group.0;
    let (to, pieces) = mpsc::channel();
    if let Some(pipe) = child.stdout.take() {
        listen(pipe, false, to.clone())?;
    }
    if let Some(pipe) = child.stderr.take() {
        listen(pipe, true, to.clone())?;
    }
    drop(to);
    let (mut said, mut errors) = (Lines::default(), Lines::default());
    let mut each = |piece: Piece| match piece.errors {
        true => errors.feed(&piece.data, heard),
        false => said.feed(&piece.data, heard),
    };
    let (status, late) = follow(child, &pieces, limit, &mut each)?;
    said.end(heard);
    errors.end(heard);
    Ok(Output {
        code: status.code(),
        signal: status.signal(),
        timed_out: late,
        cut_short: false,
        stdout: said.all,
        stderr: errors.all,
    })
}
