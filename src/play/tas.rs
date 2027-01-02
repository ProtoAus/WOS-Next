// SPDX-License-Identifier: GPL-2.0-or-later
//! Public WOS TAS, not the player's times or the run inbox. A Steam sign-in
//! and a separate confirmation on WOS are required to publish a Finder run.
pub(super) mod rec;
#[cfg(test)]
mod tests;
use super::{Game, finder::Target};
use crate::console::Console;
use std::{
    collections::BTreeMap,
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use wosnext::{Result, check, commands::Map, labfeed::Batch};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Submission {
    #[default]
    Unavailable,
    Ready,
    Uploading,
    Published,
    Pending,
}

pub struct Entry {
    pub id: usize,
    pub player: String,
    pub ticks: usize,
    pub at: u64,
}

enum Request {
    Board,
    Watch(usize, usize),
    Upload(Vec<u8>),
}
enum Reply {
    Rows(Vec<Entry>),
    Watch(Batch),
    Upload(Submission, usize),
}
type Answer = std::result::Result<Reply, String>;
struct Job {
    leg: Leg,
    rx: Receiver<Answer>,
    kind: Kind,
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Board,
    Watch,
    Upload,
}

type Leg = (usize, usize);
struct Page {
    when: Instant,
    // Distinguish an empty board from a failed read (retry with F5).
    rows: Option<Vec<Entry>>,
}

#[derive(Default)]
pub struct Board {
    map: Option<String>,
    pub(crate) allowed: bool,
    pages: BTreeMap<Leg, Page>,
    // Per-map high water marks for the optional prompt, not public standings.
    finishes: BTreeMap<Leg, usize>,
    job: Option<Job>,
    // Only the exact live finish that was attached can receive a receipt.
    attached: Option<Batch>,
    pub revision: u64,
}

fn parse(text: &str) -> Result<Vec<Entry>> {
    let mut rows = vec![];
    let mut previous = 0;
    for line in text.lines() {
        let mut fields = line.splitn(4, '\t');
        let mut next = || fields.next().ok_or("Incomplete WOS response.");
        let id = next()?.parse()?;
        let ticks = next()?.parse()?;
        let at = next()?.parse()?;
        let player = next()?.to_owned();
        check(
            id > 0
                && ticks >= previous
                && (1..=100_000).contains(&ticks)
                && !player.is_empty()
                && player.len() <= 256
                && !player.chars().any(char::is_control)
                && rows.len() < 100,
            "Invalid WOS board.",
        )?;
        rows.push(Entry {
            id,
            player,
            ticks,
            at,
        });
        previous = ticks;
    }
    Ok(rows)
}
fn verdict(text: &str) -> Result<Reply> {
    let (state, id) = text.trim().split_once(' ').unwrap_or((text.trim(), ""));
    let status = match state {
        "shown" => Submission::Published,
        "held" => Submission::Pending,
        "cancelled" => return Err("Upload cancelled.".into()),
        "unsupported" => return Err("WOS stage uploads unavailable. Nothing sent.".into()),
        "refused" => {
            return Err("WOS did not accept this run. See the upload window for details.".into());
        }
        "unknown" => return Err("Result unknown. Check your WOS uploads before retrying.".into()),
        _ => return Err("Could not open the WOS submission page.".into()),
    };
    let id = id.parse()?;
    check(id > 0, "Missing WOS run ID.")?;
    Ok(Reply::Upload(status, id))
}

fn request(map: &str, leg: Leg, op: Request) -> Result<Reply> {
    let mut cmd = Command::new("/usr/bin/python3");
    cmd.args(["-I", "-B", "-c", include_str!("tas/web.py")])
        .arg(match op {
            Request::Board => "board",
            Request::Watch(..) => "watch",
            Request::Upload(_) => "upload",
        })
        .arg(map)
        .arg(leg.0.to_string())
        .arg(leg.1.to_string());
    if let Request::Watch(id, _) = op {
        cmd.arg(id.to_string());
    }
    let upload = matches!(op, Request::Upload(_));
    let mut child = cmd
        .stdin(if upload {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "Python 3 is needed for WOS TAS.")?;
    if let Request::Upload(data) = &op {
        let sent = child.stdin.take().unwrap().write_all(data);
        if sent.is_err() {
            let _ = child.wait();
            return Err("Could not attach this TAS.".into());
        }
    }
    let output = child.wait_with_output()?;
    check(
        output.status.success(),
        if upload {
            "WOS upload needs Python 3, PyGObject and WebKitGTK 6."
        } else {
            "WOS TAS request failed. Try again later."
        },
    )?;
    match op {
        Request::Board => Ok(Reply::Rows(parse(std::str::from_utf8(&output.stdout)?)?)),
        Request::Watch(_, ticks) => Ok(Reply::Watch(rec::decode(&output.stdout, map, leg, ticks)?)),
        Request::Upload(_) => verdict(std::str::from_utf8(&output.stdout)?),
    }
}
pub(super) fn public_run(map: &str, leg: Leg, id: usize, ticks: usize) -> Result<Batch> {
    let Reply::Watch(batch) = request(map, leg, Request::Watch(id, ticks))? else {
        return Err("No WOS TAS recording.".into());
    };
    Ok(batch)
}

impl Board {
    pub(super) fn open(&mut self, name: &str) {
        *self = Self {
            // Public times aren't limited to the smaller list of maps the
            // local search worker supports. Never send paths or arbitrary text.
            map: ((1..=64).contains(&name.len())
                && !name.starts_with('-')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')))
            .then(|| name.to_ascii_lowercase()),
            ..Default::default()
        };
    }
    pub fn rows(&self, leg: Leg) -> &[Entry] {
        self.pages
            .get(&leg)
            .and_then(|p| p.rows.as_deref())
            .unwrap_or_default()
    }
    pub fn empty(&self, leg: Leg) -> &'static str {
        if !cfg!(target_os = "linux") {
            "WOS TAS requires the Linux helper."
        } else if !self.allowed {
            "WOS TAS is offline."
        } else if self.map.is_none() {
            "Unsupported TAS course."
        } else {
            match self.pages.get(&leg) {
                None => "Loading WOS TAS...",
                Some(page) if page.rows.is_some() => "No public TAS times yet.",
                Some(_) if leg.1 != 0 => "WOS stage times unavailable. F5 to retry.",
                Some(_) => "WOS TAS unavailable. F5 to retry.",
            }
        }
    }
    // A deliberate replay or upload can supersede a background read, never
    // another player action. Replacing its receiver discards a late page.
    fn action(&self) -> Option<Kind> {
        self.job
            .as_ref()
            .map(|j| j.kind)
            .filter(|k| *k != Kind::Board)
    }
    fn start(&mut self, leg: Leg, op: Request) -> Result<()> {
        let map = self.map.clone().ok_or("Unsupported TAS course.")?;
        check(self.allowed, "WOS TAS is offline.")?;
        check(self.action().is_none(), "Wait for the WOS TAS request.")?;
        let kind = match op {
            Request::Board => Kind::Board,
            Request::Watch(..) => Kind::Watch,
            Request::Upload(_) => Kind::Upload,
        };
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("wos-tas".into())
            .spawn(move || {
                let _ = tx.send(request(&map, leg, op).map_err(|e| e.to_string()));
            })?;
        self.job = Some(Job { leg, rx, kind });
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }
    pub(super) fn refresh(&mut self) {
        if self.job.is_none() {
            self.pages.clear();
            self.revision = self.revision.wrapping_add(1);
        }
    }
    fn selected(c: &Console) -> Option<Leg> {
        let b = &c.board;
        (b.tas && b.pinned).then_some(b.legs.get(b.leg)?.leg)
    }
    // A preview is not permission to play a replay. Only Tab owns selected().
    fn requested(c: &Console) -> Option<Leg> {
        Self::selected(c).or_else(|| c.lab.tas_leg())
    }
    fn fetch(&mut self, c: &Console) {
        if self.allowed
            && self.map.is_some()
            && self.job.is_none()
            && let Some(leg) = Self::requested(c)
            && self
                .pages
                .get(&leg)
                .is_none_or(|p| p.rows.is_some() && p.when.elapsed() >= Duration::from_secs(60))
            && self.start(leg, Request::Board).is_err()
        {
            self.store(leg, None);
        }
    }
    fn store(&mut self, leg: Leg, rows: Option<Vec<Entry>>) {
        self.pages.insert(
            leg,
            Page {
                when: Instant::now(),
                rows,
            },
        );
        self.revision = self.revision.wrapping_add(1);
    }
}

impl Game {
    pub fn submission(&self) -> Submission {
        if !self.tas.allowed || self.tas.map.is_none() || !self.finder.can_submit() {
            return Submission::Unavailable;
        }
        if let Some(receipt) = self.finder.receipt {
            return receipt;
        }
        if let Some(kind) = self.tas.action() {
            return if kind == Kind::Upload {
                Submission::Uploading
            } else {
                Submission::Unavailable
            };
        }
        Submission::Ready
    }
    // Only called on a worker's terminal event, never replay, pause or retry.
    pub(super) fn offer_tas(&mut self, c: &mut Console) {
        let (Some(target), Some(frame)) = (self.finder.target, self.finder.frame.as_ref()) else {
            return;
        };
        if !self.finder.can_submit() {
            return;
        }
        let ticks = frame.lead.len() - frame.zero - 1;
        let best = self.tas.finishes.entry(target.leg()).or_insert(usize::MAX);
        if ticks >= *best {
            return;
        }
        *best = ticks;
        if c.on("tas_prompt") && !self.quit && self.submission() == Submission::Ready {
            if !c.board.open {
                c.show_scores(true, true);
            }
            if let Err(e) = self.submit_tas(c) {
                c.log(&format!("TAS: {e}"));
                c.board_note(&e.to_string());
            }
        }
    }
    pub(super) fn submit_tas(&mut self, c: &mut Console) -> Result<()> {
        check(self.tas.allowed, "WOS TAS is offline.")?;
        check(
            self.tas.action().is_none(),
            "Wait for the current WOS request.",
        )?;
        check(
            self.finder.receipt.is_none(),
            "WOS has already received this TAS.",
        )?;
        check(
            self.submission() == Submission::Ready,
            "Finish a Main, Stage or Bonus search before posting.",
        )?;
        let map = Map::named(&c.level).ok_or("Unsupported TAS course.")?;
        check(
            self.tas.map.as_deref() == Some(map.name),
            "TAS map changed.",
        )?;
        let leg = self.finder.target.ok_or("No course.")?.leg();
        let frame = self.finder.frame.as_ref().ok_or("No line selected.")?;
        let body = rec::encode(map.name, leg, frame)?;
        self.tas.start(leg, Request::Upload(body))?;
        self.tas.attached = Some(frame.clone());
        c.board_note("Confirm the public upload in the WOS window.");
        Ok(())
    }
    pub(super) fn watch_tas(&mut self, c: &mut Console, id: usize) {
        let Some(leg) = Board::selected(c) else {
            return;
        };
        let Some(entry) = self.tas.rows(leg).iter().find(|r| r.id == id) else {
            return;
        };
        match self.tas.start(leg, Request::Watch(id, entry.ticks)) {
            Ok(()) => c.board_note("Loading public TAS replay..."),
            Err(e) => c.board_note(&e.to_string()),
        }
    }
    pub(super) fn poll_tas(&mut self, c: &mut Console) {
        let Some(job) = &self.tas.job else {
            if !self.quit {
                self.tas.fetch(c);
            }
            return;
        };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(_) => Err("WOS TAS worker stopped.".into()),
        };
        let Job { leg, kind, .. } = self.tas.job.take().unwrap();
        if kind == Kind::Board {
            let rows = match result {
                Ok(Reply::Rows(rows)) => Some(rows),
                _ => None,
            };
            self.tas.store(leg, rows);
            return;
        }
        self.tas.revision = self.tas.revision.wrapping_add(1);
        let attached = self.tas.attached.take();
        let message = match result {
            Ok(Reply::Rows(_)) => return,
            Ok(Reply::Watch(frame)) => {
                if !self.quit && Board::selected(c) == Some(leg) {
                    let target = match leg {
                        (0, 0) => Target::Main,
                        (0, stage) => Target::Stage(stage),
                        (bonus, 0) => Target::Bonus(bonus),
                        _ => return,
                    };
                    self.close_watch();
                    self.finder.show_line(target, frame);
                    self.finder.public_replay = true;
                    c.board_done();
                }
                return;
            }
            Ok(Reply::Upload(state, id)) => {
                self.tas.refresh();
                if self.finder.can_submit()
                    && self.finder.target.is_some_and(|t| t.leg() == leg)
                    && self.finder.frame == attached
                {
                    self.finder.receipt = Some(state);
                }
                if c.board.open {
                    c.board.tas_result(leg);
                }
                if state == Submission::Pending {
                    format!("WOS TAS #{id} received. Waiting for review.")
                } else {
                    format!("WOS TAS #{id} published.")
                }
            }
            Err(e) => format!("TAS: {e}"),
        };
        c.log(&message);
        c.board_note(&message);
    }
}
