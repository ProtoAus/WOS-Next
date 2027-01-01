// SPDX-License-Identifier: GPL-2.0-or-later
//! One complete snapshot from the linked helper, never a public bookmark.
use super::{Command, Duration, Instant, Read, Receiver, Stdio, mpsc};
use std::thread;

pub struct Profile {
    pub handle: String,
    pub stats: Vec<(String, String)>,
    pub revision: i64,
    pub items: Vec<Item>,
    pub wos: bool,
    pub steam: bool,
    pub friends: Vec<Friend>,
}
pub struct Item {
    pub id: u16,
    pub colour: u16,
    pub on: bool,
    pub can_change: bool,
    pub name: String,
}
pub struct Friend {
    pub steam: bool,
    pub handle: String,
    pub relation: Relation,
    pub seats: Vec<String>,
    pub online: bool,
    pub name: String,
}
#[derive(PartialEq)]
pub enum Relation {
    Outgoing,
    Incoming,
    Accepted,
    Blocked,
}

#[derive(Clone, Copy)]
pub(super) struct Change {
    pub revision: i64,
    pub id: u16,
    pub on: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Problem {
    Unavailable,
    Failed,
    Conflict,
    Unlinked,
}
pub(super) type Reply = Result<Profile, Problem>;

fn lower_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn handle(s: &str) -> bool {
    s.len() == 12 && lower_hex(s)
}
fn text(s: &str, limit: usize) -> Option<String> {
    if s.is_empty() || s.len() > limit * 2 || !s.len().is_multiple_of(2) || !lower_hex(s) {
        return None;
    }
    let bytes = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    let value = String::from_utf8(bytes).ok()?;
    (!value.chars().any(char::is_control)).then_some(value)
}
fn decimal<T: std::str::FromStr>(s: &str) -> Option<T> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}
fn flag(s: &str) -> Option<bool> {
    match s {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

// Keep the sections ordered and all-or-nothing. In particular, never publish a
// prefix of a truncated friend list or the rows before a failed equipment save.
fn parse(body: &str, expected: &str) -> Option<Profile> {
    let mut lines = body
        .lines()
        .map(|line| line.split_ascii_whitespace().collect::<Vec<_>>());
    if !handle(expected) || lines.next()? != ["profile", expected] {
        return None;
    }
    let mut stats = Vec::new();
    let revision = loop {
        match lines.next()?.as_slice() {
            ["stat", label, value] if stats.len() < 96 => {
                stats.push((text(label, 48)?, text(value, 96)?))
            }
            ["inventory", "-1"] => break -1,
            ["inventory", rev] => break decimal(rev)?,
            _ => return None,
        }
    };
    let mut items = Vec::new();
    let (wos, steam) = loop {
        match lines.next()?.as_slice() {
            ["item", id, colour, on, editable, name] if items.len() < 128 => {
                let id = decimal(id)?;
                if id == 0 || items.iter().any(|i: &Item| i.id == id) {
                    return None;
                }
                items.push(Item {
                    id,
                    colour: decimal(colour)?,
                    on: flag(on)?,
                    can_change: flag(editable)?
                        && revision >= 0
                        && id <= 17
                        && !(id == 4 && *on == "1"),
                    name: text(name, 72)?,
                });
            }
            ["friends", wos, steam] => break (flag(wos)?, flag(steam)?),
            _ => return None,
        }
    };
    let mut friends = Vec::new();
    loop {
        match lines.next()?.as_slice() {
            ["friend", source, id, relation, online, name, seats @ ..]
                if friends.len() < 1024
                    && handle(id)
                    && seats.len() <= 4
                    && (seats.is_empty() || *relation == "3")
                    && seats.iter().all(|s| s.len() == 32 && lower_hex(s)) =>
            {
                let from_steam = match *source {
                    "wos" if wos => false,
                    "steam" if steam && *relation == "3" => true,
                    _ => return None,
                };
                if *id == expected
                    || friends
                        .iter()
                        .any(|f: &Friend| f.handle == *id && f.steam == from_steam)
                {
                    return None;
                }
                friends.push(Friend {
                    steam: from_steam,
                    seats: seats.iter().map(|s| s.to_string()).collect(),
                    handle: id.to_string(),
                    relation: match *relation {
                        "1" => Relation::Outgoing,
                        "2" => Relation::Incoming,
                        "3" => Relation::Accepted,
                        "4" => Relation::Blocked,
                        _ => return None,
                    },
                    online: flag(online)?,
                    name: text(name, 96)?,
                });
            }
            ["done"] if lines.next().is_none() => break,
            _ => return None,
        }
    }
    Some(Profile {
        handle: expected.into(),
        stats,
        revision,
        items,
        wos,
        steam,
        friends,
    })
}

// Includes up to four 32-hex disposable roster labels per accepted contact.
const MAX_BYTES: u64 = 448 * 1024;
fn reply(body: &str, success: bool, expected: &str, change: Option<Change>) -> Reply {
    if body.len() as u64 > MAX_BYTES {
        return Err(Problem::Failed);
    }
    if !success {
        return Err(match body.trim() {
            "unavailable" => Problem::Unavailable,
            "conflict" => Problem::Conflict,
            "unlinked" => Problem::Unlinked,
            _ => Problem::Failed,
        });
    }
    let profile = parse(body, expected).ok_or(Problem::Failed)?;
    if let Some(change) = change
        && (profile.revision <= change.revision
            || !profile
                .items
                .iter()
                .any(|i| i.id == change.id && i.on == change.on))
    {
        return Err(Problem::Conflict);
    }
    Ok(profile)
}

fn command(id: &str, change: Option<Change>) -> Command {
    let mut cmd = Command::new("./sender");
    cmd.arg("--account");
    if let Some(change) = change {
        cmd.args(["equip", id])
            .arg(change.revision.to_string())
            .arg(change.id.to_string())
            .arg(if change.on { "1" } else { "0" });
    } else {
        cmd.args(["profile", id]);
    }
    cmd.stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    cmd
}

// A full snapshot can exceed pipe capacity. Drain while supervising the child,
// bounded by both bytes and time, and reap even on cancellation or read error.
fn fetch(mut cmd: Command, cancel: Receiver<()>, timeout: Duration) -> Option<(String, bool)> {
    let deadline = Instant::now() + timeout;
    let mut child = cmd.spawn().ok()?;
    let out = child.stdout.take().expect("piped");
    let (tx, rx) = mpsc::sync_channel(1);
    let reader = thread::Builder::new()
        .name("wos-profile-read".into())
        .spawn(move || {
            let mut body = String::new();
            if out.take(MAX_BYTES + 1).read_to_string(&mut body).is_ok()
                && body.len() as u64 <= MAX_BYTES
            {
                let _ = tx.send(body);
            }
        });
    while reader.is_ok() && Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => {
                let body = rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .ok()?;
                return Some((body, status.success()));
            }
            Ok(None)
                if matches!(
                    cancel.recv_timeout(Duration::from_millis(25)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) =>
            {
                ()
            }
            _ => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

pub(super) struct Job {
    pub handle: String,
    pub changing: bool,
    pub result: Receiver<Reply>,
    // Dropping the job disconnects the worker, including on identity changes.
    pub _cancel: mpsc::Sender<()>,
}
impl Job {
    pub fn start(id: &str, change: Option<Change>) -> Option<Self> {
        if !handle(id) {
            return None;
        }
        let (tx, result) = mpsc::sync_channel(1);
        let (cancel, rx) = mpsc::channel();
        let expected = id.to_owned();
        thread::Builder::new()
            .name("wos-profile".into())
            .spawn(move || {
                let result = match fetch(command(&expected, change), rx, Duration::from_secs(30)) {
                    Some((body, success)) => reply(&body, success, &expected, change),
                    None => Err(Problem::Failed),
                };
                let _ = tx.send(result);
            })
            .ok()?;
        Some(Self {
            handle: id.into(),
            changing: change.is_some(),
            result,
            _cancel: cancel,
        })
    }
}

#[cfg(test)]
mod tests;
