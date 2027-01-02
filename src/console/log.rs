// SPDX-License-Identifier: GPL-2.0-or-later
//! One bounded producer, one file owner. Never wait for storage in a frame.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    sync::mpsc::{self, SyncSender},
    thread::{self, JoinHandle},
    time::{SystemTime, UNIX_EPOCH},
};

const CURRENT: &str = "logs/console.log";
const PREVIOUS: &str = "logs/console.previous.log";

pub(super) fn sensitive(line: &str) -> bool {
    let s = line.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "passphrase",
        "token",
        "secret",
        "authorization",
        "bearer ",
        "api_key",
        "apikey",
        "private_key",
        "rcon ",
        "://",
    ]
    .iter()
    .any(|word| s.contains(word))
}

const HISTORY: &str = "logs/console.history";
fn regular_logs() -> io::Result<()> {
    fs::create_dir_all("logs")?;
    if !crate::paths::directory(&fs::symlink_metadata("logs")?) {
        return Err(io::Error::other("expected a real logs directory"));
    }
    Ok(())
}
pub(super) fn read_history() -> Vec<String> {
    if regular_logs().is_err()
        || !fs::symlink_metadata(HISTORY).is_ok_and(|m| m.is_file() && m.len() <= 256 * 1024)
    {
        return Vec::new();
    }
    fs::read_to_string(HISTORY)
        .unwrap_or_default()
        .lines()
        .take(200)
        .filter(|line| {
            line.len() <= 1024 && !sensitive(line) && line.bytes().all(|b| (32..127).contains(&b))
        })
        .map(str::to_owned)
        .collect()
}
pub(super) fn save_history(lines: &[String]) -> io::Result<()> {
    regular_logs()?;
    let tmp = format!("{HISTORY}.{}.tmp", std::process::id());
    let mut file = private_options().write(true).create_new(true).open(&tmp)?;
    let result = file
        .write_all(lines.join("\n").as_bytes())
        .and_then(|_| fs::rename(&tmp, HISTORY));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn private_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    #[cfg(windows)]
    crate::paths::no_follow(&mut options);
    options
}

struct Output {
    file: File,
    size: u64,
}
impl Output {
    fn open(append: bool) -> io::Result<Self> {
        regular_logs()?;
        let mut options = private_options();
        options.append(true);
        match fs::symlink_metadata(CURRENT) {
            Ok(m) if m.is_file() => {
                #[cfg(unix)]
                let links = std::os::unix::fs::MetadataExt::nlink(&m);
                #[cfg(windows)]
                let file = options.read(true).open(CURRENT)?;
                #[cfg(windows)]
                let links = crate::paths::links(&file)?;
                if links != 1 {
                    return Err(io::Error::other("expected a private regular console.log"));
                }
                if append {
                    #[cfg(unix)]
                    let file = options.open(CURRENT)?;
                    return Ok(Self {
                        file,
                        size: m.len(),
                    });
                }
                #[cfg(windows)]
                drop(file);
                fs::rename(CURRENT, PREVIOUS)?;
            }
            Ok(_) => return Err(io::Error::other("expected a regular console.log")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        Ok(Self {
            file: options.create_new(true).open(CURRENT)?,
            size: 0,
        })
    }
    fn write(&mut self, text: &str, limit: u64) -> io::Result<()> {
        if self.size + text.len() as u64 > limit {
            *self = Self::open(false)?;
        }
        self.file.write_all(text.as_bytes())?;
        self.size += text.len() as u64;
        Ok(())
    }
}

struct Line {
    time: SystemTime,
    text: String,
    missed: u64,
}
pub(super) struct Log {
    tx: Option<SyncSender<Line>>,
    worker: Option<JoinHandle<()>>,
    missed: u64,
}
impl Log {
    pub(super) fn start(limit: u64, append: bool) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Line>(2048);
        let worker = thread::Builder::new()
            .name("console-log".into())
            .spawn(move || {
                let mut out = Output::open(append)
                    .inspect_err(|e| eprintln!("console logging disabled: {e}"))
                    .ok();
                for Line { time, text, missed } in rx {
                    let _ = writeln!(io::stderr(), "{text}");
                    if let Some(file) = &mut out {
                        let time = time.duration_since(UNIX_EPOCH).unwrap_or_default();
                        let mut line = format!("[{}.{:03}] ", time.as_secs(), time.subsec_millis());
                        if missed > 0 {
                            line.push_str(&format!("[{missed} messages dropped] "));
                        }
                        line.push_str(&text);
                        line.push('\n');
                        if let Err(e) = file.write(&line, limit) {
                            eprintln!("console logging disabled: {e}");
                            out = None;
                        }
                    }
                }
            })?;
        Ok(Self {
            tx: Some(tx),
            worker: Some(worker),
            missed: 0,
        })
    }
    pub(super) fn send(&mut self, text: &str) {
        let line = Line {
            time: SystemTime::now(),
            text: text.into(),
            missed: self.missed,
        };
        self.missed = if self.tx.as_ref().unwrap().try_send(line).is_err() {
            self.missed + 1
        } else {
            0
        };
    }
}
impl Drop for Log {
    fn drop(&mut self) {
        // A map switch uses exec, so the caller explicitly drops the console first.
        if let Some(tx) = self.tx.take()
            && self.missed > 0
        {
            let _ = tx.send(Line {
                time: SystemTime::now(),
                text: "end of session".into(),
                missed: self.missed,
            });
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
