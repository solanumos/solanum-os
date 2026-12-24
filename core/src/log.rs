use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Instant;

use solanum_common::words::t;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::recovery::Veil;

pub const FOLDER: &str = "/run/solanum/install";
pub const PACKED: &str = "/run/solanum/install.zip";
const NAME: &str = "install.log";
const HIDDEN: &str = "(hidden)";
const ALONE: u32 = 0o700;
const PRIVATE: u32 = 0o600;
const SHOWN: u32 = 0o644;

#[derive(Default)]
pub struct Filter {
    secrets: Vec<String>,
    veil: Veil,
}

pub struct Log {
    folder: PathBuf,
    file: File,
    filter: Filter,
    began: Instant,
    broken: Option<String>,
}

fn escaped(secret: &str) -> String {
    let json = serde_json::Value::from(secret).to_string();
    json[1..json.len() - 1].to_string()
}

impl Filter {
    pub fn new(secrets: &[&str]) -> Filter {
        let mut all: Vec<String> = Vec::new();
        for secret in secrets.iter().filter(|secret| !secret.is_empty()) {
            all.extend([secret.to_string(), escaped(secret)]);
        }
        all.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        all.dedup();
        Filter {
            secrets: all,
            veil: Veil::default(),
        }
    }

    pub fn line(&mut self, line: &str) -> String {
        let mut text = line.to_string();
        for secret in &self.secrets {
            if text.contains(secret.as_str()) {
                text = text.replace(secret.as_str(), HIDDEN);
            }
        }
        self.veil.over(&text)
    }

    pub fn text(&mut self, text: &str) -> String {
        let lines: Vec<String> = text.lines().map(|line| self.line(line)).collect();
        match lines.is_empty() {
            true => String::new(),
            false => lines.join("\n") + "\n",
        }
    }
}

fn failed(path: &Path) -> impl Fn(io::Error) -> String + '_ {
    move |error| t("Can't write %s: %s", &[&path.display(), &error])
}

fn open(path: &Path, fresh: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).mode(PRIVATE);
    options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    match fresh {
        true => options.truncate(true).open(path),
        false => options.append(true).open(path),
    }
}

impl Log {
    pub fn begin(folder: &Path, secrets: &[&str]) -> Result<Log, String> {
        match DirBuilder::new().mode(ALONE).create(folder) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                return Err(failed(folder)(error));
            }
            _ => {}
        }
        let path = folder.join(NAME);
        Ok(Log {
            folder: folder.to_path_buf(),
            file: open(&path, false).map_err(failed(&path))?,
            filter: Filter::new(secrets),
            began: Instant::now(),
            broken: None,
        })
    }

    pub fn line(&mut self, text: &str) -> String {
        let text = self.filter.line(text);
        let since = self.began.elapsed().as_millis();
        let line = format!("[{:>6}.{:03}] {text}\n", since / 1000, since % 1000);
        if let Err(error) = self.file.write_all(line.as_bytes()) {
            self.broken.get_or_insert(error.to_string());
        }
        text
    }

    pub fn file(&mut self, name: &str, text: &str) {
        let text = self.filter.text(text);
        let written = open(&self.folder.join(name), true)
            .and_then(|mut file| file.write_all(text.as_bytes()));
        if let Err(error) = written {
            self.line(&failed(Path::new(name))(error));
        }
    }

    pub fn broken(&mut self) -> Option<String> {
        self.broken.take()
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn pack(&self, to: &Path) -> Result<(), String> {
        pack(&self.folder, to).map_err(failed(to))
    }
}

fn pack(folder: &Path, to: &Path) -> io::Result<()> {
    let beside = to.with_extension("new");
    let file = open(&beside, true)?;
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(SHOWN);
    let mut zip = ZipWriter::new(file);
    for (name, path) in files(folder)? {
        let inside = format!("solanum-install/{name}");
        zip.start_file(inside, options).map_err(io::Error::other)?;
        io::copy(&mut File::open(path)?, &mut zip)?;
    }
    let file = zip.finish().map_err(io::Error::other)?;
    file.set_permissions(fs::Permissions::from_mode(SHOWN))?;
    file.sync_all()?;
    fs::rename(&beside, to)
}

pub fn files(folder: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().into_string();
        if let (Ok(name), true) = (name, entry.file_type()?.is_file()) {
            found.push((name, entry.path()));
        }
    }
    found.sort();
    Ok(found)
}
