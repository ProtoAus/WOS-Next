// SPDX-License-Identifier: GPL-2.0-or-later
//! Tells a program of the player's own when a run was saved, so that it can
//! send the time somewhere, and shows what it answers. The game itself sends
//! nothing and knows no address. The program is the file `sender` beside
//! runs/. Without it nothing here happens, and no map, setting, bind or
//! recording can name another one.
//!
//! It is started as `sender --auto GAME` in the folder of the game. A line
//! `ok TEXT` or `bad TEXT` is shown on the screen, any other in the console.
//! Leaving with 75 asks to be started again later. It has to lower its own
//! priority, and should go on when the game ends.
use crate::{console::Console, play::saves::Saves};
#[cfg(unix)]
use std::{env, os::unix::process::CommandExt, process::Command};
use std::{
    io::{self, BufRead, BufReader, Read},
    path::Path,
    process::{Child, Stdio},
    sync::mpsc::{Receiver, Sender as To, channel},
    time::{Duration, Instant},
};

const FILE: &str = "sender";
/// What an earlier game could not send any more. Not while this one starts.
const FIRST: Duration = Duration::from_secs(10);
const AGAIN: [Duration; 4] = [
    Duration::from_secs(20),
    Duration::from_secs(60),
    Duration::from_secs(120),
    Duration::from_secs(300),
];
const LATER: i32 = 75;
/// Of all it says. More is not read.
const MOST: u64 = 64 << 10;
/// What fits on the screen.
const LINE: usize = 160;

#[derive(Debug, PartialEq)]
enum Told {
    Good(String),
    Bad(String),
    Note(String),
    /// It ended. Whether it wants to be asked again.
    Over(bool),
}

/// Lives on when the map changes.
#[derive(Default)]
pub struct Sender {
    work: Option<(To<()>, Receiver<Told>)>,
    next: Option<Instant>,
    tries: usize,
    busy: bool,
    /// Told once, not after every run.
    trouble: String,
}

#[cfg(windows)]
fn start(_: &Path, _: Stdio) -> io::Result<Child> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "sender requires Unix",
    ))
}

#[cfg(unix)]
fn start(program: &Path, out: Stdio) -> io::Result<Child> {
    // Nothing here may make the standard library copy the whole game first:
    // no working directory, no code between.
    Command::new(program)
        .arg("--auto")
        .arg(env::current_exe()?)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(Stdio::null())
        // Ctrl-C in the terminal is meant for the game.
        .process_group(0)
        .spawn()
}

fn read(line: &[u8]) -> Told {
    let plain = |b: &u8| b.is_ascii_graphic() || *b == b' ';
    let line = line.iter().copied().filter(plain).take(LINE);
    let line: String = line.map(char::from).collect();
    match line.split_once(' ') {
        Some(("ok", text)) => Told::Good(text.into()),
        Some(("bad", text)) => Told::Bad(text.into()),
        _ => Told::Note(line),
    }
}

fn ask(program: &Path, told: &To<Told>) -> io::Result<bool> {
    let mut child = start(program, Stdio::piped())?;
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out.take(MOST)).split(b'\n') {
            let line = line?;
            // Nobody listens any more while the game ends.
            let _ = told.send(read(&line));
        }
    }
    let code = child.wait()?.code();
    if !matches!(code, Some(0 | LATER)) {
        let _ = told.send(Told::Note(format!("{FILE} failed")));
    }
    Ok(code == Some(LATER))
}

impl Sender {
    pub fn available(&self) -> bool {
        self.work.is_some()
    }

    /// Only for a player at the keys: not for a test or a picture.
    pub fn open(playing: bool, c: &mut Console) -> Self {
        let program = Path::new(".").join(FILE);
        if !cfg!(unix) || !playing || !program.is_file() {
            return Self::default();
        }
        c.log(if c.on("run_send") {
            "New best times are sent by ./sender. run_send 0 stops that."
        } else {
            "./sender is there, but run_send is 0: no times are sent."
        });
        let mut s = Self::with(program.into());
        s.next = Some(Instant::now() + FIRST);
        s
    }

    fn with(program: Box<Path>) -> Self {
        let (asked, todo) = channel::<()>();
        let (told, answers) = channel();
        std::thread::spawn(move || {
            for () in todo {
                let again = ask(&program, &told).unwrap_or_else(|e| {
                    let _ = told.send(Told::Note(format!("{FILE}: {e}")));
                    false
                });
                let _ = told.send(Told::Over(again));
            }
        });
        Self {
            work: Some((asked, answers)),
            ..Self::default()
        }
    }

    /// Once a frame. `kept`: a run is on the disk since the last one.
    pub fn frame(&mut self, kept: bool, now: Instant, s: &mut Saves, c: &mut Console) {
        let Some((asked, answers)) = &self.work else {
            return;
        };
        if kept {
            (self.next, self.tries) = (Some(now), 0);
        }
        if !self.busy && self.next.is_some_and(|t| t <= now) && c.on("run_send") {
            self.next = None;
            self.busy = asked.send(()).is_ok();
        }
        while let Ok(told) = answers.try_recv() {
            match told {
                Told::Good(text) => {
                    c.log(&text);
                    s.news(&text, false);
                    self.trouble.clear();
                    // Original WOS boards never change as a result of a Next
                    // upload. Refresh only an already-open personal view.
                    c.placement_changed();
                }
                Told::Bad(text) if text == self.trouble => {}
                Told::Bad(text) => {
                    c.log(&text);
                    s.news(&text, true);
                    self.trouble = text;
                }
                Told::Note(text) => c.log(&text),
                Told::Over(again) => {
                    self.busy = false;
                    // A run saved meanwhile comes first.
                    if again && self.next.is_none() {
                        self.next = Some(now + AGAIN[self.tries.min(AGAIN.len() - 1)]);
                        self.tries += 1;
                    }
                }
            }
        }
    }

    /// The game ends: what it saved last is still sent, without it.
    pub fn finish(self, kept: bool, c: &Console) {
        let open = kept || self.busy || self.next.is_some_and(|t| t <= Instant::now());
        if self.work.is_some() && open && c.on("run_send") {
            let _ = start(&Path::new(".").join(FILE), Stdio::null());
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
