// SPDX-License-Identifier: GPL-2.0-or-later
//! Ask the installed account helper for a private seat *before* joining the
//! bundled guest room. Never trust a public bookmark, persona or console input
//! as a ticket. No window, browser, network or child wait on the frame thread.
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Login {
    pending: Option<Receiver<Answer>>,
    session: Option<Session>,
    pub note: &'static str,
}

enum Answer {
    Guest,
    Unsupported,
    Failed,
    Private(Session),
}

struct Session {
    folder: PathBuf,
    handle: Option<String>,
    portrait: Option<Vec<u8>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        // Never walk a tree, delete a user-selected profile or follow a link.
        if self.folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            for name in ["ticket", "address", "server.der", "host"] {
                let _ = fs::remove_file(self.folder.join(name));
            }
            let _ = fs::remove_dir(&self.folder);
        }
    }
}

fn session_name(line: &str) -> Option<&str> {
    let name = line.strip_prefix("relay ")?;
    let id = name.strip_prefix("session-")?;
    (id.len() == 16
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(name)
}

// Older helpers return only a session. Never infer a handle from the suffix.
fn seat_fields(line: &str) -> Option<(&str, Option<String>)> {
    let (seat, handle) = match line.rsplit_once(' ') {
        Some((s, id)) if s.starts_with("relay ") => (s, Some(crate::console::browser::handle(id)?)),
        _ => (line, None),
    };
    Some((session_name(seat)?, handle))
}

fn same_pin(guest: &Path, seat: &Path) -> crate::pack::Result<bool> {
    // No automatic redirect to a different endpoint or certificate. Let the
    // normal QUIC client check the profile, scope and ticket again at connect.
    for (name, cap) in [("address", 64), ("server.der", 8192)] {
        let a = guest.join(name);
        let b = seat.join(name);
        if !a.symlink_metadata()?.is_file()
            || !b.symlink_metadata()?.is_file()
            || wosnext::bounded(&a, cap)? != wosnext::bounded(&b, cap)?
        {
            return Ok(false);
        }
    }
    Ok(!seat.join("guest").try_exists()? && seat.join("ticket").symlink_metadata()?.is_file())
}

fn fetch(guest: &Path) -> Option<Answer> {
    let root = env::var_os("WOS_INBOX_KEYS")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config/wos-inbox")))?;
    let mut child = Command::new("./sender")
        .args(["--account", "auto-relay"])
        .env("WOS_LOCAL_PORTRAIT", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(7);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    child
        .stdout
        .take()?
        .take(96)
        .read_to_string(&mut out)
        .ok()?;
    let line = out.strip_suffix('\n')?;
    match line {
        "unlinked" => Some(Answer::Guest),
        "unavailable" => Some(Answer::Unsupported),
        _ => {
            let (name, handle) = seat_fields(line)?;
            let folder = root.join(name);
            if !folder.symlink_metadata().ok()?.is_dir() {
                return None;
            }
            let mut seat = Session {
                folder,
                handle,
                portrait: None,
            };
            if !same_pin(guest, &seat.folder).unwrap_or(false) {
                return Some(Answer::Unsupported);
            }
            // The same server under the same name. Without it: its address.
            let _ = fs::copy(guest.join("host"), seat.folder.join("host"));
            seat.portrait = seat.handle.as_deref().and_then(super::portrait::cached);
            Some(Answer::Private(seat))
        }
    }
}

impl Login {
    pub fn start(&mut self, guest: PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.note = "Checking multiplayer identity";
        self.pending = Some(rx);
        let _ = thread::Builder::new()
            .name("wos-seat".into())
            .spawn(move || {
                let _ = tx.send(fetch(&guest).unwrap_or(Answer::Failed));
            });
    }
    pub fn cancel(&mut self) {
        self.pending = None;
        self.note = "Disconnected";
    }
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn private(&self) -> bool {
        self.session.is_some()
    }
    pub fn path<'a>(&'a self, guest: &'a Path) -> &'a Path {
        self.session.as_ref().map_or(guest, |s| &s.folder)
    }
    pub fn take_portrait(&mut self) -> Option<(String, Option<Vec<u8>>)> {
        let session = self.session.as_mut()?;
        Some((session.handle.clone()?, session.portrait.take()))
    }
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let answer = match rx.try_recv() {
            Ok(a) => a,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Answer::Failed,
        };
        self.pending = None;
        self.note = match answer {
            Answer::Private(seat) => {
                self.session = Some(seat);
                "Joining linked room"
            }
            Answer::Guest => "Guest",
            Answer::Unsupported => "Guest · host has no linked seat",
            Answer::Failed => "Guest · account unavailable",
        };
        // A failed refresh must not silently turn a private reconnect into a guest.
        if self.session.is_some() {
            self.note = "Joining linked room";
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fresh_sessions_not_saved_profiles() {
        let name = "session-abcdef0123456789";
        assert_eq!(seat_fields(&format!("relay {name}")), Some((name, None)));
        assert_eq!(
            seat_fields(&format!("relay {name} c0ffee012345")),
            Some((name, Some("c0ffee012345".into())))
        );
        for bad in ["abcde", "012345678901 nope", "../file", "zzzzzzzzzzzz"] {
            assert!(seat_fields(&format!("relay {name} {bad}")).is_none());
        }
        assert_eq!(
            session_name("relay session-abcdef0123456789"),
            Some("session-abcdef0123456789")
        );
        for line in [
            "relay ../../online",
            "relay relay-abcdef0123456789",
            "relay session-000000000000000/",
            "relay session-0000000000000000\nquit",
        ] {
            assert!(session_name(line).is_none());
        }
    }
    #[test]
    #[ignore = "requires disposable game, sender, TLS inbox and WSR6 relay; see account_smoke.py"]
    fn automatic_seat() {
        use crate::{console::Console, play::Game, social::Room};
        let expected = env::var("WOS_TEST_ALIAS").unwrap();
        let game = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        let mut console = Console::new("", true);
        let mut room = Room::automatic("online");
        let deadline = Instant::now() + Duration::from_secs(12);
        while !room.connected() {
            room.frame(&game, &mut console, Instant::now());
            assert!(Instant::now() < deadline, "automatic join timed out");
            thread::sleep(Duration::from_millis(10));
        }
        let name = room.client().unwrap().name().unwrap();
        if expected == "Guest" {
            assert!(name.starts_with("Guest"));
        } else {
            assert_eq!(name, expected);
        }
        if let Some(handle) = room.disconnect() {
            handle.join().unwrap();
        }
    }

    #[test]
    fn late_result_cannot_undo_leave() {
        let (tx, rx) = mpsc::channel();
        let mut login = Login {
            pending: Some(rx),
            ..Default::default()
        };
        tx.send(Answer::Guest).unwrap();
        login.cancel();
        assert!(!login.poll() && !login.pending());
    }
}
