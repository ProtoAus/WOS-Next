// SPDX-License-Identifier: GPL-2.0-or-later
//! Personal records are display data. They are not console commands, relay
//! credentials, local finishes or a way to claim an original WOS rank.
use super::{ACCOUNT, Browser, Console, Event, Rect, Scroll, inside, part};
pub mod profile;
mod tabs;
pub use tabs::{EQUIP, TABS, Tab};
#[cfg(test)]
mod tests;
use std::{
    io::{BufRead, BufReader, Read},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    time::{Duration, Instant},
};

/// Only an explicit unlinked reply or an expired interactive challenge can
/// offer a new link. A missing helper or a network failure proves neither.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum SignIn {
    #[default]
    Checking,
    Ready,
    Opening,
    Expired,
    Problem(&'static str, &'static str),
}

#[derive(Default)]
pub struct Account {
    pub enabled: bool,
    pub open: bool,
    pub linked: Option<String>,
    pub status: &'static str,
    pub pin: Option<String>,
    copy_feedback: Option<(bool, Instant)>,
    pub scroll: Scroll,
    pub hover: Option<usize>,
    drag: Option<f32>,
    pub rows: Vec<Row>,
    pub tab: Tab,
    profile: Option<profile::Profile>,
    profile_job: Option<profile::Job>,
    request_profile: bool,
    pub profile_problem: Option<profile::Problem>,
    pub selected_item: Option<usize>,
    pub saved: bool,
    pub upload: bool,
    pub multiplayer: String,
    pub refresh_seat: bool,
    pub sign_in: SignIn,
    worker: Option<Receiver<String>>,
    expires: Option<Instant>,
    complete: bool,
    skipped_rows: bool,
    remember: bool,
    refresh_after: Option<Instant>,
}

pub struct Row {
    pub source: String,
    pub map: String,
    pub route: String,
    pub ms: u64,
    pub place: u32,
}

fn atom(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-+.".contains(&c))
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| c.is_ascii_hexdigit())
}
impl Row {
    fn parse(fields: &[&str]) -> Option<Self> {
        let ["row", source, map, track, leg, ms, place, style] = fields else {
            return None;
        };
        if !matches!(
            *source,
            "next" | "local" | "ranked" | "momentum" | "ksf" | "community" | "wos"
        ) || !atom(map, 128)
            || !atom(style, 24)
        {
            return None;
        }
        let track: u16 = track.parse().ok()?;
        let leg: u16 = leg.parse().ok()?;
        let ms: u32 = ms.parse().ok()?;
        let place: u32 = place.parse().ok()?;
        if place == 0 || ms == 0 {
            return None;
        }
        Some(Self {
            source: match *source {
                "next" => "Next".into(),
                "local" => "Next local".into(),
                _ => format!("WOS {source}"),
            },
            map: map.to_string(),
            route: format!("{} / {style}", super::route_name((track, leg), false)),
            ms: ms.into(),
            place,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Records,
    Placement,
    Link,
}

fn work(action: Action, tx: SyncSender<String>) -> std::io::Result<()> {
    let op = match action {
        Action::Records | Action::Placement => "records",
        Action::Link => "link",
    };
    let mut child = Command::new("./sender")
        .args(["--account", op])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let out = child.stdout.take().expect("piped");
    if !forward_records(out, &tx) {
        let _ = child.kill();
    }
    child.wait()?;
    Ok(())
}

// inbox/player.py: 256 Next placements plus the last legal original
// board offset (200,000) and a final full page. Never trust the reported total.
const MAX_RECORDS: usize = 256 + 200_000 + 5000;

fn forward_records(out: impl Read, tx: &SyncSender<String>) -> bool {
    let mut reader = BufReader::new(out);
    // PIN, linked handle and terminal status. Bound *each* read too: an
    // unterminated line must not allocate the budget of the entire history.
    for _ in 0..MAX_RECORDS + 3 {
        let mut line = String::new();
        if (&mut reader).take(258).read_line(&mut line).is_err() || line.pop() != Some('\n') {
            return false;
        }
        if line.ends_with('\r') {
            line.pop();
        }
        if line.len() > 256 {
            return false;
        }
        let terminal = matches!(
            line.as_str(),
            "done"
                | "partial"
                | "board-down"
                | "unlinked"
                | "unavailable"
                | "failed"
                | "setup"
                | "expired"
                | "revoked"
                | "refused"
                | "busy"
                | "taken"
        );
        if tx.send(line).is_err() {
            return false;
        }
        if terminal {
            return true;
        }
    }
    false
}

pub const COPY_CODE: usize = 4;
/// From here on, a row of the list instead of a button.
pub const ROW: usize = 1000;

pub struct Panel {
    pub frame: Rect,
    pub list: Rect,
    pub rows: usize,
    pub scale: f32,
    pub controls: [Option<Rect>; EQUIP + 1],
}
impl Panel {
    pub fn track(&self) -> Rect {
        let [x, y, w, h] = self.list;
        [x + w, y, 14. * self.scale, h]
    }
    pub fn thumb(&self, a: &Account) -> (f32, f32) {
        let [_, y, _, h] = self.list;
        let height = (h * self.rows as f32 / a.count().max(self.rows) as f32)
            .max(24. * self.scale)
            .min(h);
        let max = a.count().saturating_sub(self.rows).max(1);
        (y + (h - height) * a.scroll.position / max as f32, height)
    }
    pub fn hit(&self, at: [f32; 2]) -> Option<usize> {
        self.controls
            .iter()
            .position(|r| r.is_some_and(|r| inside(r, at)))
    }
}

impl Account {
    /// What a controller can point at: a button, or an item of the list.
    pub(in crate::console) fn spot(&self, at: [f32; 2], screen: [f32; 2]) -> Option<usize> {
        let p = self.panel(screen);
        p.hit(at).or_else(|| {
            (self.tab == Tab::Items && self.linked.is_some() && inside(p.list, at))
                .then(|| {
                    (self.scroll.range(self.count(), p.rows))
                        .find(|&i| inside(self.scroll.row(p.list, p.rows, i), at))
                })
                .flatten()
                .map(|i| ROW + i)
        })
    }
    pub(in crate::console) fn selected_row(&self) -> Option<usize> {
        (self.tab == Tab::Items && self.linked.is_some())
            .then_some(self.selected_item)
            .flatten()
            .map(|i| ROW + i)
    }
    pub fn panel(&self, [w, h]: [f32; 2]) -> Panel {
        let linked = self.linked.is_some();
        let s = (h / 880.).min(w / 1200.).clamp(0.8, 1.65);
        let width = (w - 40. * s).min(if linked { 1240. } else { 660. } * s);
        let height = (h - 48. * s).min(if linked { 1000. } else { 460. } * s);
        let x = ((w - width) / 2.).round();
        let y = ((h - height) / 2.).round();
        let frame = [x, y, width, height];
        let list = [
            x + 16. * s,
            y + 206. * s,
            width - 32. * s,
            (height - 278. * s).max(1.),
        ];
        let row = if self.tab == Tab::Records { 35. } else { 43. };
        let rows = (list[3] / (row * s)).floor().max(1.) as usize;
        let mut controls = [None; EQUIP + 1];
        if linked {
            let tabs = [list[0], y + 85. * s, list[2], 39. * s];
            for i in 0..Tab::ALL.len() {
                controls[TABS + i] = Some(part(tabs, i, Tab::ALL.len()));
            }
            if self.tab == Tab::Items {
                controls[EQUIP] = Some([x + width - 165. * s, y + 132. * s, 145. * s, 32. * s]);
            }
        }
        if self.pin.is_some() {
            let button = 132. * s;
            controls[COPY_CODE] = Some([
                x + width - 36. * s - button,
                y + height * 0.5 + s,
                button,
                52. * s,
            ]);
        }
        let bottom = y + height - 58. * s;
        let mut right = x + width - 20. * s;
        for (i, visible) in [
            (3, true),
            (1, !self.busy() && !self.changing() && !self.can_link()),
            (0, self.can_link()),
        ] {
            if visible {
                let bw = if i == 0 {
                    184.
                } else if i == 3 {
                    108.
                } else {
                    122.
                };
                let bw = (bw * s).min((width - 56. * s) / 3.);
                right -= bw;
                controls[i] = Some([right, bottom, bw, 38. * s]);
                right -= 8. * s;
            }
        }
        Panel {
            frame,
            list,
            rows,
            scale: s,
            controls,
        }
    }
    pub(super) fn animate(&mut self, screen: [f32; 2], now: Instant) -> bool {
        let rows = self.panel(screen).rows;
        self.scroll.clamp(self.count().saturating_sub(rows));
        let clear = self.copy_feedback.is_some_and(|(_, until)| now >= until);
        if clear {
            self.copy_feedback = None;
        }
        self.scroll.advance(now) || clear
    }
    pub fn copy_caption(&self) -> &'static str {
        match self.copy_feedback {
            Some((true, _)) => "Copied!",
            Some((false, _)) => "Copy failed",
            None => "Copy code",
        }
    }
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    pub fn can_link(&self) -> bool {
        matches!(self.sign_in, SignIn::Ready | SignIn::Expired)
            && self.linked.is_none()
            && !self.busy()
    }
    fn start(&mut self, action: Action) {
        if !cfg!(unix) || self.busy() || self.changing() || !self.enabled {
            return;
        }
        if action != Action::Placement {
            self.clear_profile();
            self.request_profile = true;
        }
        let (tx, rx) = mpsc::sync_channel(128);
        if std::thread::Builder::new()
            .name("wos-account".into())
            .spawn(move || {
                if let Err(error) = work(action, tx.clone()) {
                    let _ = tx.send(
                        if error.kind() == std::io::ErrorKind::NotFound {
                            "setup"
                        } else {
                            "failed"
                        }
                        .into(),
                    );
                }
            })
            .is_err()
        {
            self.clear_profile();
            self.profile_problem = Some(profile::Problem::Failed);
            self.status = "Could not refresh records. Press F5 to retry.";
            self.sign_in =
                SignIn::Problem("Could not start sign-in", "Try again or restart the game.");
            return;
        }
        self.worker = Some(rx);
        self.copy_feedback = None;
        self.pin = None;
        self.complete = false;
        self.skipped_rows = false;
        self.remember = action == Action::Link;
        self.sign_in = match action {
            Action::Records | Action::Placement => SignIn::Checking,
            Action::Link => SignIn::Opening,
        };
        self.hover = None;
        self.refresh_after = None;
        self.linked = None;
        self.scroll.jump(0.);
        self.drag = None;
        self.rows.clear();
        self.expires = Some(
            Instant::now() + Duration::from_secs(if action == Action::Link { 325 } else { 35 }),
        );
    }
    fn line(&mut self, line: &str) {
        if self.complete {
            return;
        }
        self.copy_feedback = None;
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        match fields.as_slice() {
            ["pin", pin]
                if self.remember
                    && self.linked.is_none()
                    && pin.len() == 8
                    && pin.bytes().all(|b| b.is_ascii_digit()) =>
            {
                self.pin = Some(pin.to_string());
                return;
            }
            ["linked", id] if self.linked.is_none() && hex(id, 12) => {
                self.pin = None;
                let id = id.to_ascii_lowercase();
                if self.profile.as_ref().is_some_and(|p| p.handle != id)
                    || self.profile_job.as_ref().is_some_and(|j| j.handle != id)
                {
                    self.clear_profile();
                    self.switch_tab(Tab::Records);
                }
                self.linked = Some(id);
                self.sign_in = SignIn::Checking;
                self.status = "Loading personal records...";
                return;
            }
            ["linked" | "row", ..] if self.linked.is_none() => return,
            ["row", ..] => {
                if self.rows.len() < MAX_RECORDS
                    && let Some(row) = Row::parse(&fields)
                {
                    self.rows.push(row);
                } else {
                    self.skipped_rows = true;
                }
                return;
            }
            _ => (),
        }
        self.complete = true;
        let had_code = self.pin.take().is_some() && self.remember;
        if self.linked.is_none() || !matches!(line, "done" | "partial" | "board-down") {
            self.clear_profile();
            if self.linked.is_none() {
                self.switch_tab(Tab::Records);
            } else {
                self.profile_problem = Some(if line == "unlinked" {
                    profile::Problem::Unlinked
                } else {
                    profile::Problem::Failed
                });
            }
        }
        if self.linked.is_some() {
            self.status = match line {
                "done" if !self.skipped_rows => {
                    "Original WOS ranks and verified Next placements are tracked separately."
                }
                "done" | "partial" => "Partial history shown. Press F5 to refresh.",
                "board-down" => "Could not load all original WOS records. F5 to retry.",
                _ => "Could not load all records. Press F5 to retry.",
            };
            return;
        }
        self.sign_in = match line {
            "unlinked" => SignIn::Ready,
            "expired" if had_code => SignIn::Expired,
            "expired" => SignIn::Problem(
                "Sign-in expired",
                "Check your link again before requesting a new code.",
            ),
            "setup" => SignIn::Problem(
                "Setup needed",
                "Ask your host for a personal invitation and the account helper.",
            ),
            "unavailable" => SignIn::Problem(
                "Linking unavailable",
                "Ask your host if this server supports Steam linking.",
            ),
            "revoked" => SignIn::Problem(
                "Invitation not accepted",
                "Ask your host to check your personal invitation.",
            ),
            "refused" if had_code => SignIn::Problem(
                "Code not accepted",
                "Check your link again, then use a new code from this game.",
            ),
            "refused" => SignIn::Problem(
                "Access denied",
                "Check with your host that this invitation belongs to you.",
            ),
            "taken" => SignIn::Problem(
                "Account already paired",
                "Use the original invitation or contact your host.",
            ),
            "busy" => SignIn::Problem(
                "Too many attempts",
                "Wait a moment before checking your link again.",
            ),
            _ if had_code => SignIn::Problem(
                "Sign-in interrupted",
                "Check your browser and connection, then check your link again.",
            ),
            _ => SignIn::Problem(
                "Could not check Steam link",
                "Check your connection and try again.",
            ),
        };
    }
    fn poll(&mut self) -> bool {
        let mut changed = false;
        for _ in 0..128 {
            let Some(rx) = self.worker.as_ref() else {
                break;
            };
            match rx.try_recv() {
                Ok(line) => {
                    self.line(&line);
                    // A large profile can take several requests. Time out a
                    // stalled stream, not a refresh that's still making progress.
                    if self.linked.is_some() && !self.complete {
                        self.expires = Some(Instant::now() + Duration::from_secs(35));
                    }
                    changed = true;
                }
                Err(TryRecvError::Empty) if self.expires.is_some_and(|d| Instant::now() < d) => {
                    break;
                }
                Err(_) => {
                    self.worker = None;
                    if !self.complete {
                        self.line("failed");
                    }
                    return true;
                }
            }
        }
        changed
    }
}

impl Browser {
    pub fn progress_panel(&self, index: usize) -> Rect {
        let l = &self.layout;
        [l.left, l.detail][index]
    }
    pub fn records_panel(&self) -> Panel {
        let mut p = self.account.panel(self.layout.screen);
        // Returning players may have a verified account but no public bookmark.
        // Offer an explicit shortcut; never replace another rider's bookmark.
        if self.story.allow_public
            && self.story.public.profile.is_empty()
            && self.account.linked.is_some()
            && self.account.profile_problem != Some(profile::Problem::Unlinked)
            && !self.account.busy()
            && let Some([x, y, _, h]) = p.controls[1]
        {
            let w = 166. * p.scale;
            p.controls[2] = Some([x - w - 8. * p.scale, y, w, h]);
        }
        p
    }
    pub fn records_button(&self) -> Rect {
        let l = &self.layout;
        let w = (179. * l.scale).min(l.detail[2] - 129. * l.scale);
        let h = l.filters[3];
        [
            l.detail[0] + l.detail[2] - w - 10. * l.scale,
            l.detail[1] + (l.header() - h) * 0.5,
            w,
            h,
        ]
    }
}

impl Console {
    pub(crate) fn placement_changed(&mut self) {
        if let Some(b) = self.browser.as_mut()
            && b.account.open
            && b.account.enabled
        {
            // Coalesce a batch of verified stage results without interrupting
            // sign-in. A closed F11 always fetches on the next explicit open.
            b.account.refresh_after = Some(Instant::now() + Duration::from_secs(2));
        }
    }
    pub(crate) fn account_frame(&mut self) {
        let Some(b) = self.browser.as_mut() else {
            return;
        };
        let polled = b.account.poll();
        let profile_changed = b.account.poll_profile();
        if b.account.open
            && b.account.tab == Tab::Records
            && b.account.profile_job.is_none()
            && !b.account.busy()
            && b.account.linked.is_some()
            && !b.account.remember
            && b.account.refresh_after.is_some_and(|t| Instant::now() >= t)
        {
            b.account.start(Action::Placement);
        } else if !polled && !profile_changed {
            return;
        }
        b.changed();
        if b.account.remember
            && let Some(id) = b.account.linked.clone()
        {
            b.account.remember = false;
            b.account.refresh_seat = true;
            let _ = self.set("wos_profile", &id, true);
        }
    }
    pub(super) fn account_input(&mut self, e: &Event, key: &str) -> bool {
        let upload = self.on("run_send");
        let b = self.browser.as_mut().unwrap();
        let records = b.page == ACCOUNT
            && !b.drawer()
            && e.kind == 6
            && e.key == 1
            && inside(b.records_button(), [e.x, e.y]);
        if !b.account.open {
            let a = &mut b.account;
            if !a.enabled
                || !(records || e.kind == 2 && key == "f11" && e.clicks == 0 && e.ctrl == 0)
            {
                return false;
            }
            #[cfg(feature = "menu-web")]
            if b.download.is_some() {
                return false;
            }
            a.open = true;
            a.hover = None;
            a.drag = None;
            a.upload = upload;
            if !a.changing() {
                a.switch_tab(Tab::Records);
                a.start(Action::Records);
            }
        } else {
            let panel = b.records_panel();
            let a = &mut b.account;
            let page = panel.rows;
            let max = a.count().saturating_sub(page);
            let click = e.kind == 6 && e.key == 1 && e.clicks <= 1;
            if (5..=7).contains(&e.kind) {
                self.mouse = [e.x, e.y];
                a.hover = panel.hit(self.mouse);
                let (top, height) = panel.thumb(a);
                if click && max > 0 && inside(panel.track(), self.mouse) {
                    a.drag = Some(if (top..top + height).contains(&e.y) {
                        e.y - top
                    } else {
                        height * 0.5
                    });
                }
                if let Some(grab) = a.drag {
                    a.selected_item = None;
                    let f = ((e.y - panel.list[1] - grab) / (panel.list[3] - height).max(1.))
                        .clamp(0., 1.);
                    a.scroll.jump(f * max as f32);
                    if e.kind == 7 {
                        a.drag = None;
                    }
                }
            }
            let mouse = if click { a.hover } else { None };
            let copy = mouse == Some(COPY_CODE)
                || (e.kind == 2 && e.clicks == 0 && e.ctrl == 1 && key == "c");
            let key = if e.kind == 2 && e.clicks == 0 && e.ctrl == 0 {
                Some(key)
            } else {
                None
            };
            if copy && let Some(pin) = a.pin.as_deref() {
                // Only on explicit input. Never copy the grouped display text or
                // read the user's clipboard back to check for success.
                let ok = crate::video::copy(pin);
                a.copy_feedback = Some((ok, Instant::now() + Duration::from_secs(2)));
            } else if matches!(key, Some("escape" | "f11")) || mouse == Some(3) {
                a.copy_feedback = None;
                a.open = false;
                a.drag = None;
            } else if mouse == Some(2)
                && let Some(id) = a.linked.clone()
            {
                a.open = false;
                b.go(ACCOUNT);
                let _ = self.set("wos_profile", &id, true);
                return true;
            } else if key == Some("f5") || mouse == Some(1) {
                if !a.busy() && !a.changing() && a.enabled {
                    a.refresh_seat = true;
                    a.start(Action::Records);
                }
            } else if (matches!(key, Some("return" | "keypadenter")) || mouse == Some(0))
                && a.can_link()
            {
                a.start(Action::Link);
            } else if a.tab_input(&panel, key, mouse, click, self.mouse) {
                // The active tab handled selection or navigation.
            } else if e.kind == 8 {
                a.selected_item = None;
                a.scroll.by(-3. * e.dy, max);
            } else {
                match key {
                    Some("home") => a.scroll.jump(0.),
                    Some("end") => a.scroll.jump(max as f32),
                    Some("up") => a.scroll.by(-1., max),
                    Some("down") => a.scroll.by(1., max),
                    Some("pageup") => a.scroll.by(-(page as f32), max),
                    Some("pagedown") => a.scroll.by(page as f32, max),
                    _ if (5..=7).contains(&e.kind) => {}
                    _ => return true,
                }
            }
        }
        b.changed();
        true
    }
}
