// SPDX-License-Identifier: GPL-2.0-or-later
//! Personal records are display data. They are not console commands, relay
//! credentials, local finishes or a way to claim an original WOS rank.
use super::{ACCOUNT, Browser, Console, Event, Rect, Scroll, inside};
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
    pub upload: bool,
    pub multiplayer: String,
    pub refresh_seat: bool,
    pub sign_in: SignIn,
    worker: Option<Receiver<String>>,
    expires: Option<Instant>,
    complete: bool,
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
    Link,
}

fn work(action: Action, tx: SyncSender<String>) -> std::io::Result<()> {
    let op = match action {
        Action::Records => "records",
        Action::Link => "link",
    };
    let mut child = Command::new("./sender")
        .args(["--account", op])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let out = child.stdout.take().expect("piped");
    let mut complete = false;
    for line in BufReader::new(out.take(2 << 20)).lines().take(5400) {
        let Ok(line) = line else {
            break;
        };
        if line.len() > 256 {
            break;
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
            break;
        }
        if terminal {
            complete = true;
            break;
        }
    }
    if !complete {
        let _ = child.kill();
    }
    child.wait()?;
    Ok(())
}

pub const COPY_CODE: usize = 4;

pub struct Panel {
    pub frame: Rect,
    pub list: Rect,
    pub rows: usize,
    pub scale: f32,
    pub controls: [Option<Rect>; 5],
}
impl Panel {
    pub fn track(&self) -> Rect {
        let [x, y, w, h] = self.list;
        [x + w, y, 14. * self.scale, h]
    }
    pub fn thumb(&self, a: &Account) -> (f32, f32) {
        let [_, y, _, h] = self.list;
        let height = (h * self.rows as f32 / a.rows.len().max(self.rows) as f32)
            .max(24. * self.scale)
            .min(h);
        let max = a.rows.len().saturating_sub(self.rows).max(1);
        (y + (h - height) * a.scroll.position / max as f32, height)
    }
    pub fn hit(&self, at: [f32; 2]) -> Option<usize> {
        self.controls
            .iter()
            .position(|r| r.is_some_and(|r| inside(r, at)))
    }
}

impl Account {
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
            y + 154. * s,
            width - 32. * s,
            (height - 226. * s).max(1.),
        ];
        let rows = (list[3] / (35. * s)).floor().max(1.) as usize;
        let mut controls = [None; 5];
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
            (1, !self.busy() && !self.can_link()),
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
        self.scroll.clamp(self.rows.len().saturating_sub(rows));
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
        if self.busy() || !self.enabled {
            return;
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
            self.status = "Could not refresh records. Press F5 to retry.";
            self.sign_in =
                SignIn::Problem("Could not start sign-in", "Try again or restart the game.");
            return;
        }
        self.worker = Some(rx);
        self.copy_feedback = None;
        self.pin = None;
        self.complete = false;
        self.remember = action == Action::Link;
        self.sign_in = match action {
            Action::Records => SignIn::Checking,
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
        self.copy_feedback = None;
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        match fields.as_slice() {
            ["pin", pin]
                if self.remember
                    && self.linked.is_none()
                    && !self.complete
                    && pin.len() == 8
                    && pin.bytes().all(|b| b.is_ascii_digit()) =>
            {
                self.pin = Some(pin.to_string());
                return;
            }
            ["linked", id] if hex(id, 12) => {
                self.pin = None;
                self.linked = Some(id.to_ascii_lowercase());
                self.sign_in = SignIn::Checking;
                self.status = "Loading personal records...";
                return;
            }
            ["row", ..] if self.linked.is_some() && self.rows.len() < 5256 => {
                if let Some(row) = Row::parse(&fields) {
                    self.rows.push(row);
                }
                return;
            }
            _ => (),
        }
        self.complete = true;
        let had_code = self.pin.take().is_some() && self.remember;
        if self.linked.is_some() {
            self.status = match line {
                "done" => "Original WOS ranks and verified Next placements are tracked separately.",
                "partial" => "Latest 5000 WOS results shown. Next placements are separate.",
                "board-down" => "Original WOS records unavailable. F5 to retry.",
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
        let [x, y, w, h] = [l.left, l.detail][index];
        let head = 76. * l.scale;
        [x, y + head, w, h - head]
    }
    pub fn records_panel(&self) -> Panel {
        let mut p = self.account.panel(self.layout.screen);
        // Returning players may have a verified account but no public bookmark.
        // Offer an explicit shortcut; never replace another rider's bookmark.
        if self.story.allow_public
            && self.story.public.profile.is_empty()
            && self.account.linked.is_some()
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
        let w = (215. * l.scale).min(l.detail[2] - 24.);
        [
            l.detail[0] + l.detail[2] - w - 12.,
            l.left[1] + 12. * l.scale,
            w,
            40. * l.scale,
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
        if b.account.open
            && !b.account.busy()
            && b.account.linked.is_some()
            && !b.account.remember
            && b.account.refresh_after.is_some_and(|t| Instant::now() >= t)
        {
            b.account.start(Action::Records);
        } else if !polled {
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
            a.start(Action::Records);
        } else {
            let panel = b.records_panel();
            let a = &mut b.account;
            let page = panel.rows;
            let max = a.rows.len().saturating_sub(page);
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
                if !a.busy() && a.enabled {
                    a.refresh_seat = true;
                    a.start(Action::Records);
                }
            } else if (matches!(key, Some("return" | "keypadenter")) || mouse == Some(0))
                && a.can_link()
            {
                a.start(Action::Link);
            } else if e.kind == 8 {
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
