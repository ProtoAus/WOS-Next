// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Activity, CAPACITY, Result, Scope, cup,
    directory::{self, ACTIVITY, DIRECTORY},
    transport,
    wire::*,
};
use quinn::{Connection, Endpoint, RecvStream, SendStream, rustls};
use std::{
    collections::VecDeque,
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    time::{interval, sleep, timeout},
};

mod arenas;
mod ranks;

const SEND: Duration = Duration::from_millis(50);
const TICK: Duration = Duration::from_millis(15);
const DELAY: Duration = Duration::from_millis(100);
const STALE: Duration = Duration::from_millis(450);
const CHAT_LINES: usize = 5;
const HISTORY: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Joining,
    Online,
    Offline,
}

#[derive(Clone, Copy, Debug)]
pub struct Ghost {
    /// Stable for one membership; segment changes only at a discontinuity.
    pub id: u32,
    pub segment: u64,
    pub gear: u8,
    pub pose: Pose,
    pub alpha: f32,
    pub paint: [u32; 2],
    pub velocity: [f32; 3],
    pub phase: f32,
}

#[derive(Clone, Copy)]
struct Received(Instant, Sample);

// Cosmetic playback only. Measure once per sample, not once per rendered
// frame. Keep the unwrapped step so interpolation crosses cycle 5 -> 0.
struct Playback {
    received: Received,
    show: Instant,
    velocity: [f32; 3],
    phase: f32,
    step: f32,
}
impl Playback {
    fn next_show(&self, Received(now, sample): Received, elapsed: Duration) -> Instant {
        let Received(at, last) = self.received;
        let slots = sample.seq - last.seq;
        // Use the simulation clock when consistent with the send cadence. A
        // paused client can still turn; a sequence gap can also be loss.
        let span = match slots {
            1..=4 if elapsed.abs_diff(SEND * slots as u32) <= SEND / 2 => elapsed,
            1 => SEND,
            _ => (now - at).max(SEND),
        };
        // Slew toward arrival time instead of playing network jitter as speed
        // changes. Bound the queue even under clock skew or a packet burst.
        let predicted = self.show + span;
        let nominal = now + DELAY;
        let show = if predicted < nominal {
            predicted + (nominal - predicted) / 16
        } else {
            predicted - (predicted - nominal) / 16
        };
        show.clamp(nominal - SEND, nominal + SEND)
    }
}

pub struct Member {
    id: u32,
    name: String,
    roster: Option<String>,
    samples: VecDeque<Playback>,
    segment: u64,
    activity: Activity,
}
impl Member {
    /// Connection generation, unlike the reusable pose slot.
    pub fn id(&self) -> u32 {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn activity(&self) -> &Activity {
        &self.activity
    }
    /// Relay-asserted, disposable seat label for private contact matching.
    pub fn roster_label(&self) -> Option<&str> {
        self.roster.as_deref()
    }
    pub fn slot(&self) -> usize {
        self.id as usize % CAPACITY
    }
    fn new(id: u32, name: String) -> Self {
        Self {
            id,
            name,
            roster: None,
            samples: VecDeque::with_capacity(6),
            segment: 0,
            activity: Activity::default(),
        }
    }
    fn accept(&mut self, item: Received) {
        let Received(now, sample) = item;
        if sample.id != self.id {
            return;
        }
        if let Some(previous) = self.samples.back() {
            let Received(at, last) = previous.received;
            if sample.seq <= last.seq || now < at {
                return;
            }
            let (a, b) = (last.pose, sample.pose);
            if a.cut != b.cut
                || b.tick < a.tick
                || b.tick - a.tick > 20
                || now - at > DELAY * 2
                || (0..3).any(|i| (a.feet[i] - b.feet[i]).abs() > 768.)
            {
                self.samples.clear();
            }
        }
        if self.samples.is_empty() {
            self.segment = sample.seq;
        }
        let mut next = Playback {
            received: item,
            show: now + DELAY,
            velocity: [0.; 3],
            phase: 0.,
            step: 0.,
        };
        if let Some(previous) = self.samples.back() {
            let last = previous.received.1.pose;
            next.phase = previous.phase;
            let elapsed = TICK * (sample.pose.tick - last.tick) as u32;
            next.show = previous.next_show(item, elapsed);
            if !elapsed.is_zero() {
                let delta: [f32; 3] = std::array::from_fn(|i| sample.pose.feet[i] - last.feet[i]);
                next.velocity = delta.map(|x| x / elapsed.as_secs_f32());
                // Same walk cycle as the local rider: three keys every 80
                // units, bounded at 3.5 footfalls per second.
                next.step =
                    (delta[0].hypot(delta[1]) * (3. / 80.)).min(elapsed.as_secs_f32() * 10.5);
                next.phase = (previous.phase + next.step).rem_euclid(6.);
            }
        }
        if self.samples.len() == 6 {
            self.samples.pop_front();
        }
        self.samples.push_back(next);
    }
    pub fn ghost(&self, now: Instant) -> Option<Ghost> {
        self.sample(now, Duration::ZERO)
    }
    /// The watched rider is on the full-rate path (normally 50 ms updates).
    /// Leave a packet plus jitter headroom instead of the ordinary two-packet
    /// display buffer. This never predicts past a received pose or ages it early.
    pub fn follow(&self, now: Instant) -> Option<Ghost> {
        self.sample(now, Duration::from_millis(32))
    }
    fn sample(&self, now: Instant, advance: Duration) -> Option<Ghost> {
        let play = now + advance;
        let mut frame = self.samples.back()?;
        let Received(at, last) = frame.received;
        let age = now.saturating_duration_since(at);
        if age >= STALE {
            return None;
        }
        let alpha = ((STALE - age).as_secs_f32() / 0.2).min(1.);
        let mut pose = last.pose;
        let mut phase = frame.phase;
        for (i, next) in self.samples.iter().enumerate() {
            let Received(arrival, sample) = next.received;
            if next.show > play {
                frame = next;
                phase = frame.phase;
                pose = if i == 0 {
                    sample.pose
                } else {
                    let previous = &self.samples[i - 1];
                    // After an underrun, start at the held pose, not halfway
                    // through an interval we couldn't have displayed.
                    let start = previous.show.max(arrival + advance);
                    let f = play.saturating_duration_since(start).as_secs_f32()
                        / (next.show - start).as_secs_f32();
                    phase -= frame.step * (1. - f);
                    previous.received.1.pose.between(sample.pose, f)
                };
                break;
            }
        }
        Some(Ghost {
            id: self.id,
            segment: self.segment,
            gear: self.activity.gear,
            pose,
            alpha,
            paint: self.activity.paint,
            velocity: frame.velocity,
            phase,
        })
    }
}

struct Cup {
    snapshot: cup::Snapshot,
    commands: mpsc::Sender<(u32, String)>,
}

#[derive(Default)]
struct Mail {
    control: VecDeque<Event>,
    cup: Option<Cup>,
    arena: Option<arenas::Feed>,
    ranks: Option<ranks::Feed>,
    latency: Option<Duration>,
    local: Option<(Pose, u32)>,
    epochs: [(u32, u32); CAPACITY],
    incoming: [Option<Received>; CAPACITY],
}
impl Mail {
    // Tokio mpsc::try_recv can park if a sender was descheduled mid-publish.
    // Instead, take the complete batch or skip it. Only the worker retries.
    fn take_control(mail: &Mutex<Self>) -> Option<VecDeque<Event>> {
        Some(std::mem::take(&mut mail.try_lock().ok()?.control))
    }
    async fn post(mail: &Mutex<Self>, event: Event) {
        loop {
            {
                let mut mail = mail.lock().unwrap();
                if mail.control.len() < 32 {
                    mail.control.push_back(event);
                    return;
                }
            }
            sleep(Duration::from_millis(5)).await;
        }
    }
    fn store(&mut self, at: Instant, sample: Sample) {
        if sample.id == 0 {
            return;
        }
        let slot = &mut self.incoming[sample.id as usize % CAPACITY];
        if slot.is_none_or(|Received(_, p)| (p.id, p.seq) < (sample.id, sample.seq)) {
            *slot = Some(Received(at, sample));
        }
    }
}

// Only fixed local explanations (no paths, tokens or network error strings)
// can appear on the HUD when admission fails.
type Event = std::result::Result<Message, &'static str>;

const NO_REPLY: &str = "The lobby server does not answer";
const STILL_HERE: &str = "Waiting for your last session to close";
const REMOVED: &str = "Removed from room";
const FULL: &str = "The lobby is full";
const VERSION: &str = "This version of the game is too old or too new for the lobby";
const REFUSED: &str = "The lobby is full or needs another version of the game";

/// One anonymous session per selected directory. Reuse only for reconnects.
/// The handle is generated on the worker; it never goes in a shared profile.
#[derive(Default, Clone)]
pub struct GuestSession(Arc<std::sync::OnceLock<[u8; 32]>>, ranks::Racer);
impl GuestSession {
    /// Lets servers with rankings recognise this player again. Each gets
    /// another key, so that no server can pass one off at the next.
    pub fn race_as(&self, secret: [u8; 32], name: &str) {
        self.1.set(secret, name);
    }
    /// The same guest after the game was restarted. The caller decides how
    /// long that may be remembered.
    pub fn restored(key: [u8; 32]) -> Self {
        Self(Arc::new(key.into()), Default::default())
    }
    /// None before the first connection attempt.
    pub fn secret(&self) -> Option<[u8; 32]> {
        self.0.get().copied()
    }
    fn key(&self) -> Result<[u8; 32]> {
        if let Some(key) = self.0.get() {
            return Ok(*key);
        }
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(|_| "cannot initialize guest session")?;
        Ok(*self.0.get_or_init(|| key))
    }
}

/// Sole game-thread handle. No network wait, file access, lock wait, or
/// unbounded catch-up in frame(). Dropping the handle cancels even a handshake.
pub struct Client {
    status: Status,
    me: Option<String>,
    members: Vec<Member>,
    mail: Arc<Mutex<Mail>>,
    problem: Option<&'static str>,
    chat: mpsc::Sender<Message>,
    cup: Option<Cup>,
    arena: Option<arenas::Feed>,
    ranks: Option<ranks::Feed>,
    id: u32,
    directory: bool,
    activity: Activity,
    // Last local epoch echoed by the relay, in reliable receive order.
    received_epoch: u32,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
    lines: VecDeque<(Instant, String, bool)>,
    history: VecDeque<(String, bool)>,
    muted: Vec<String>,
    next: Instant,
}
impl Client {
    pub fn connect(dir: &Path, revision: &str) -> Result<Self> {
        Self::connect_in(dir, revision, Scope::Local)
    }
    pub fn connect_in(dir: &Path, revision: &str, scope: Scope) -> Result<Self> {
        Self::start(dir, revision, scope, None)
    }
    pub fn connect_directory(dir: &Path, revision: &str, scope: Scope) -> Result<Self> {
        Self::resume_directory(dir, revision, scope, &GuestSession::default())
    }
    pub fn resume_directory(
        dir: &Path,
        revision: &str,
        scope: Scope,
        session: &GuestSession,
    ) -> Result<Self> {
        Self::start(dir, revision, scope, Some(session.clone()))
    }
    fn start(
        dir: &Path,
        revision: &str,
        scope: Scope,
        session: Option<GuestSession>,
    ) -> Result<Self> {
        let directory = session.is_some();
        let revision = course_id(revision)?;
        let dir = dir.to_owned();
        let mail = Arc::new(Mutex::new(Mail::default()));
        let (chat, out) = mpsc::channel(4);
        let (cancel, stop) = tokio::sync::oneshot::channel();
        let shared = mail.clone();
        let handle = thread::Builder::new()
            .name("surf-room".into())
            .spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    let _ = rt.block_on(network(&dir, revision, scope, shared, out, stop, session));
                }
            })?;
        Ok(Self {
            directory,
            activity: Activity::default(),
            received_epoch: 0,
            status: Status::Joining,
            me: None,
            members: Vec::with_capacity(CAPACITY),
            mail,
            problem: None,
            chat,
            cup: None,
            arena: None,
            ranks: None,
            id: 0,
            cancel: Some(cancel),
            thread: Some(handle),
            lines: VecDeque::new(),
            history: VecDeque::new(),
            muted: vec![],
            next: Instant::now(),
        })
    }
    fn cancel(&mut self) {
        if let Some(tx) = self.cancel.take() {
            let _ = tx.send(());
        }
    }
    /// Stop sending now. A future join can check is_finished() without waiting.
    pub fn disconnect(mut self) -> thread::JoinHandle<()> {
        self.cancel();
        self.thread.take().unwrap()
    }
    /// Optional orderly join for command-line programs, never used in a frame.
    pub fn shutdown(self) {
        let _ = self.disconnect().join();
    }
    pub fn status(&self) -> Status {
        self.status
    }
    pub fn problem(&self) -> Option<&'static str> {
        self.problem
    }
    /// Only retry transient loss. A rejected or misconfigured invitation and
    /// an explicit removal require user action, not a background reconnect loop.
    pub fn retryable(&self) -> bool {
        self.status == Status::Offline
            && matches!(self.problem, None | Some(NO_REPLY | STILL_HERE | FULL))
    }
    /// Not let in, for a reason an older relay does not tell. It can be a full
    /// lobby or a ticket that ran out, so it is worth a patient retry.
    pub fn refused(&self) -> bool {
        self.status == Status::Offline && self.problem == Some(REFUSED)
    }
    pub fn latency(&self) -> Option<Duration> {
        self.mail.try_lock().ok()?.latency
    }
    pub fn name(&self) -> Option<&str> {
        self.me.as_deref()
    }
    pub fn members(&self) -> &[Member] {
        &self.members
    }
    /// Absent on classic rooms and directories without tournament support.
    pub fn cup(&self) -> Option<&cup::Snapshot> {
        self.cup.as_ref().map(|c| &c.snapshot)
    }
    /// True means queued, not accepted by the referee.
    pub fn cup_send(&self, cmd: cup::Command) -> bool {
        let Some(cup) = &self.cup else { return false };
        let text = cmd.encode();
        (1..=CUP_COMMAND).contains(&text.len())
            && cup.commands.try_send((self.activity.epoch, text)).is_ok()
    }
    /// The browser needs the whole directory. The in-game HUD only needs
    /// peers sharing this exact BSP, independent of which stage they're on.
    pub fn peers(&self) -> impl Iterator<Item = &Member> {
        self.members
            .iter()
            .filter(|m| !self.directory || self.activity.same_map(&m.activity))
    }
    pub fn lines(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.lines.iter().map(|x| x.1.as_str())
    }
    /// The local scrollback never goes to the console log or back to the relay.
    pub fn history(&self) -> impl DoubleEndedIterator<Item = &str> {
        self.history.iter().map(|x| x.0.as_str())
    }
    pub fn say(&self, text: &str) -> bool {
        self.send_text(if self.directory { GLOBAL } else { SAY }, 0, text)
    }
    pub fn say_map(&self, text: &str) -> bool {
        (!self.directory || self.activity.epoch != 0) && self.send_text(SAY, 0, text)
    }
    pub fn tell(&self, name: &str, text: &str) -> bool {
        self.directory
            && self
                .members
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(name))
                .is_some_and(|to| self.send_text(DIRECT, to.id, text))
    }
    fn send_text(&self, kind: u8, target: u32, text: &str) -> bool {
        self.status == Status::Online
            && valid_chat(text)
            && self
                .chat
                .try_send(Message(kind, target, text.to_owned()))
                .is_ok()
    }
    pub fn activity(&self) -> &Activity {
        &self.activity
    }
    /// Different streams: the cup's Loaded command cannot race the directory's
    /// activity change. Wait for the relay's echo of this map generation.
    pub fn map_acknowledged(&self) -> bool {
        self.received_epoch != 0 && self.received_epoch == self.activity.epoch
    }
    /// Publish a committed map or route only. Retry on a full bounded queue.
    pub fn publish(&mut self, next: Activity) -> bool {
        if !self.directory || self.status != Status::Online || next.epoch < self.activity.epoch {
            return false;
        }
        if self.activity == next {
            return true;
        }
        if next.epoch == self.activity.epoch && !next.same_map(&self.activity) {
            return false;
        }
        if next.map.len() > 128
            || next.gear > 3
            || next
                .arena_mode()
                .is_some_and(|mode| !self.can_join_arena(mode))
        {
            return false;
        }
        let text = next.encode();
        if Activity::decode(&text).as_ref() != Some(&next)
            || self.chat.try_send(Message(ACTIVITY, 0, text)).is_err()
        {
            return false;
        }
        if next.epoch != self.activity.epoch {
            if let Some(feed) = &mut self.arena {
                feed.snapshot = None;
            }
            for m in &mut self.members {
                m.samples.clear()
            }
            self.lines.retain(|(_, _, local)| !local);
            self.history.retain(|(_, local)| !local);
        }
        self.activity = next;
        true
    }
    /// Transfer local preferences when replacing this connection. Chat is
    /// filtered only in frame(), so transfer before the first frame is enough.
    pub fn swap_mutes(&mut self, names: &mut Vec<String>) {
        std::mem::swap(&mut self.muted, names);
    }
    pub fn mute(&mut self, name: &str, muted: bool) -> bool {
        let Some(person) = self
            .members
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
        else {
            return false;
        };
        self.muted.retain(|n| *n != person.name);
        if muted {
            self.muted.push(person.name.clone());
        }
        true
    }
    fn line(&mut self, now: Instant, line: String) {
        if self.lines.len() == CHAT_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back((now, line, true));
    }
    fn event(&mut self, now: Instant, Message(kind, id, text): Message) {
        match kind {
            WELCOME if self.me.is_none() => {
                self.status = Status::Online;
                self.id = id;
                self.line(now, format!("Connected as {text}"));
                self.me = Some(text);
            }
            JOIN if self.members.len() < CAPACITY - 1
                && self.members.iter().all(|m| m.id != id) =>
            {
                if !self.directory {
                    self.line(now, format!("{text} joined"));
                }
                self.members.push(Member::new(id, text));
            }
            LEAVE => {
                if let Some(i) = self.members.iter().position(|m| m.id == id) {
                    let p = self.members.remove(i);
                    if !self.directory || self.activity.same_map(&p.activity) {
                        self.line(now, format!("{} left", p.name));
                    }
                }
            }
            SAY | GLOBAL | DIRECT | SENT => {
                let local = kind == SAY;
                if self.directory
                    && local
                    && (self.received_epoch == 0 || self.received_epoch != self.activity.epoch)
                    || !self.directory && !local
                {
                    return;
                }
                let member = self.members.iter().find(|m| m.id == id);
                if local
                    && self.directory
                    && id != 0
                    && !member.is_some_and(|m| self.activity.same_map(&m.activity))
                {
                    return;
                }
                let (name, activity) = if id == 0 {
                    (self.name(), &self.activity)
                } else if let Some(m) = member {
                    (Some(m.name()), &m.activity)
                } else {
                    return;
                };
                let Some(name) = name else { return };
                if kind != SENT && self.muted.iter().any(|n| n == name) {
                    return;
                }
                let line = match kind {
                    GLOBAL if activity.epoch != 0 => {
                        format!("[Global] [{}] {name}: {text}", activity.map)
                    }
                    GLOBAL => format!("[Global] [Lobby] {name}: {text}"),
                    DIRECT => format!("[From {name}] {text}"),
                    SENT => format!("[To {name}] {text}"),
                    _ if self.directory => format!("[Map] {name}: {text}"),
                    _ => format!("{name}: {text}"),
                };
                if self.history.len() == HISTORY {
                    self.history.pop_front();
                }
                self.history.push_back((line.clone(), local));
                if self.lines.len() == CHAT_LINES {
                    self.lines.pop_front();
                }
                self.lines.push_back((now, line, local));
            }
            ACTIVITY if self.directory && id == 0 => {
                if let Some(a) = Activity::decode(&text)
                    && a.same_map(&self.activity)
                    && a.epoch == self.activity.epoch
                {
                    self.received_epoch = a.epoch;
                }
            }
            ACTIVITY if self.directory && text.starts_with("seat ") => {
                // Legacy clients ignore this non-map activity. Membership is
                // ordered, and leaving drops the label along with the member.
                if let Some(m) = self.members.iter_mut().find(|m| m.id == id)
                    && m.roster.is_none()
                {
                    m.roster = directory::roster_label(&text[5..]).map(str::to_owned);
                }
            }
            ACTIVITY if self.directory => {
                if let Some(m) = self.members.iter_mut().find(|m| m.id == id)
                    && let Some(a) = Activity::decode(&text)
                {
                    let was_here = self.activity.same_map(&m.activity);
                    let is_here = self.activity.same_map(&a);
                    if a.epoch != m.activity.epoch {
                        m.samples.clear()
                    }
                    m.activity = a;
                    if was_here != is_here && self.received_epoch == self.activity.epoch {
                        let verb = if is_here { "joined" } else { "left" };
                        let line = format!("{} {verb}", m.name);
                        self.line(now, line);
                    }
                }
            }
            NOTICE => self.line(now, text),
            _ => (),
        }
    }
    pub fn frame(&mut self, now: Instant, local: Option<Pose>) {
        if self.status == Status::Offline {
            return;
        }
        while self
            .lines
            .front()
            .is_some_and(|(t, _, _)| now.saturating_duration_since(*t) > Duration::from_secs(10))
        {
            self.lines.pop_front();
        }
        let done = self.thread.as_ref().unwrap().is_finished();
        if let Some(batch) = Mail::take_control(&self.mail) {
            for event in batch {
                match event {
                    Ok(msg) => self.event(now, msg),
                    Err(reason) => self.problem = Some(reason),
                }
            }
        }
        if done {
            self.status = Status::Offline;
            self.cup = None;
            self.arena = None;
            self.ranks = None;
            self.id = 0;
            self.members.clear();
            self.me = None;
            self.lines.clear();
            self.history.clear();
            return;
        }
        if self.status != Status::Online || now < self.next {
            return;
        }
        let Ok(mut mail) = self.mail.try_lock() else {
            return;
        };
        self.next = now + Duration::from_millis(8);
        if let Some(latest) = mail.cup.take() {
            self.cup = Some(latest);
        }
        if self.cup.as_ref().is_some_and(|c| c.commands.is_closed()) {
            self.cup = None;
        }
        if let Some(latest) = mail.ranks.take() {
            // A guest's name there is their name in the lobby as well.
            let me = latest.standings().me.as_ref().filter(|me| me.guest);
            if let Some(me) = me.filter(|_| self.me.is_some()) {
                self.me = Some(me.name.clone());
            }
            self.ranks = Some(latest);
        }
        if self.ranks.as_ref().is_some_and(ranks::Feed::closed) {
            self.ranks = None;
        }
        if let Some(mut feed) = mail.arena.take() {
            // A status-only update (e.g. failure of the other driver) must
            // not interrupt playback of an otherwise healthy match.
            if feed.snapshot.is_none()
                && let Some(previous) = &mut self.arena
            {
                feed.snapshot = previous.snapshot.take();
            }
            self.arena = Some(feed);
        }
        if self.arena.as_ref().is_some_and(|f| f.commands.is_closed()) {
            self.arena = None;
        }
        let arena = self.activity.arena_mode().is_some();
        mail.local = local
            .filter(|p| !arena && p.valid() && (!self.directory || self.activity.epoch != 0))
            .map(|p| (p, self.activity.epoch));
        for p in &mut self.members {
            if let Some(item) = mail.incoming[p.slot()].take() {
                if self.directory
                    && (arena
                        || !p.activity.same_map(&self.activity)
                        || mail.epochs[p.slot()] != (p.activity.epoch, self.activity.epoch))
                {
                    continue;
                }
                p.accept(item);
            }
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(windows)]
mod basic_udp;

fn invitation(
    dir: &Path,
    scope: Scope,
    session: Option<&GuestSession>,
) -> Result<(Endpoint, SocketAddr, [u8; 32], &'static [u8])> {
    if scope == Scope::Internet && session.is_none() {
        return Err("internet invitations require directory mode".into());
    }
    let addr = scope.address(dir)?;
    let mut roots = rustls::RootCertStore::empty();
    roots.add(invite_file(&dir.join("server.der"), 8192, false)?.into())?;
    let (key, protocol): (_, &'static [u8]) =
        if scope == Scope::Internet && dir.join("guest").try_exists()? {
            if dir.join("ticket").try_exists()?
                || invite_file(&dir.join("guest"), 32, false)? != directory::GUEST
            {
                return Err("ambiguous public profile".into());
            }
            (session.ok_or("not a directory")?.key()?, directory::GUEST)
        } else {
            (
                ticket(&dir.join("ticket"))?,
                if session.is_some() {
                    DIRECTORY
                } else {
                    PROTOCOL
                },
            )
        };
    let mut config = quinn::ClientConfig::with_root_certificates(Arc::new(roots))?;
    config.transport_config(transport(session.is_some()));
    let bind = match scope {
        Scope::Local => SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
        Scope::Internet if addr.is_ipv6() => SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, 0)),
        Scope::Lan | Scope::Internet => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
    };
    let endpoint = Endpoint::client(bind);
    #[cfg(windows)]
    let endpoint = match endpoint {
        // Some Winsock providers (notably Wine) don't support the optional
        // control-message socket options used by quinn-udp. Only replace the
        // datagram transport; keep QUIC and the exact same pinned TLS config.
        Err(e)
            if matches!(e.raw_os_error(), Some(10042 | 10045))
                || e.kind() == std::io::ErrorKind::Unsupported =>
        {
            basic_udp::client(bind)
        }
        other => other,
    };
    let mut ep = endpoint?;
    ep.set_default_client_config(config);
    Ok((ep, addr, key, protocol))
}

fn closed_with(conn: &Connection, code: u32) -> bool {
    matches!(conn.close_reason(), Some(quinn::ConnectionError::ApplicationClosed(ref close)) if close.error_code == code.into())
}

async fn network(
    dir: &Path,
    revision: [u8; 16],
    scope: Scope,
    mail: Arc<Mutex<Mail>>,
    out: mpsc::Receiver<Message>,
    mut stop: tokio::sync::oneshot::Receiver<()>,
    session: Option<GuestSession>,
) -> Result<()> {
    let directory = session.is_some();
    let racer = session
        .as_ref()
        .and_then(|s| s.1.hello(&dir.join("server.der")));
    let Ok((ep, addr, key, protocol)) = invitation(dir, scope, session.as_ref()) else {
        Mail::post(
            &mail,
            Err("The online profile of this game is damaged. Download the game again"),
        )
        .await;
        return Ok(());
    };
    let name = match scope {
        Scope::Local => "localhost".to_string(),
        Scope::Lan | Scope::Internet => addr.ip().to_string(),
    };
    let moved = {
        // Not on this runtime: a dead name server must not hold up the exit.
        let (found, answer) = tokio::sync::oneshot::channel();
        let dir = dir.to_owned();
        thread::spawn(move || found.send(scope.moved(&dir, addr)));
        tokio::select! {
            _ = &mut stop => return Ok(()),
            a = timeout(Duration::from_secs(2), answer) => a.ok().and_then(|a| a.ok()).flatten(),
        }
    };
    let join = |to: SocketAddr| {
        let (ep, name, mail) = (&ep, &name, &mail);
        async move {
            // The name stays the one in the pinned certificate.
            let conn = ep.connect(to, name)?.await?;
            let hello = async {
                let (mut tx, mut rx) = conn.open_bi().await?;
                tx.write_all(protocol).await?;
                tx.write_all(&revision).await?;
                tx.write_all(&key).await?;
                let welcome = Message::read(&mut rx).await?;
                Result::Ok((tx, rx, welcome))
            };
            let (tx, rx, welcome) = match hello.await {
                Ok(session) => session,
                Err(e) => {
                    for (code, why) in [
                        (1, REMOVED),
                        (super::STILL_HERE, STILL_HERE),
                        (super::FULL, FULL),
                        (super::VERSION, VERSION),
                        // What relays before these codes said to all three.
                        (0, REFUSED),
                    ] {
                        if closed_with(&conn, code) {
                            return Err(why.into());
                        }
                    }
                    return Err(e);
                }
            };
            if welcome.0 != WELCOME {
                return Err("not admitted".into());
            }
            let id = welcome.1;
            Mail::post(mail, Ok(welcome)).await;
            Result::Ok((conn, tx, rx, id))
        }
    };
    let joining = async {
        if let Some(to) = moved
            && let Ok(Ok(session)) = timeout(Duration::from_secs(5), join(to)).await
        {
            return Ok(session);
        }
        match timeout(Duration::from_secs(5), join(addr)).await {
            Ok(Ok(session)) => Ok(session),
            Err(_) => Err(NO_REPLY),
            Ok(Err(e)) => Err(match e.downcast_ref::<quinn::ConnectionError>() {
                Some(quinn::ConnectionError::TimedOut | quinn::ConnectionError::Reset) => NO_REPLY,
                _ => [REMOVED, STILL_HERE, FULL, VERSION]
                    .into_iter()
                    .find(|why| e.to_string() == *why)
                    .unwrap_or(REFUSED),
            }),
        }
    };
    let (conn, tx, rx, id) = tokio::select! {
        _ = &mut stop => return Ok(()),
        result = joining => match result {
            Ok(session) => session,
            Err(why) => {
                Mail::post(&mail, Err(why)).await;
                return Ok(());
            }
        },
    };
    let (echo, epochs) = watch::channel(0);
    let (arena_open, opened) = tokio::sync::oneshot::channel();
    let result = tokio::select! {
        _ = stop => Ok(()),
        result = notices(rx, &mail, echo) => result,
        result = chat(tx,out) => result,
        result = poses(&conn, &mail,directory) => result,
        never = optional_stream(cup_stream(&conn, &mail, id, epochs.clone())), if directory => never,
        never = optional_stream(arenas::stream(&conn, &mail, epochs, arena_open)), if directory => never,
        never = optional_stream(ranks::stream(&conn, &mail, racer, opened)), if directory => never,
    };
    if closed_with(&conn, 1) {
        Mail::post(&mail, Err(REMOVED)).await;
    }
    conn.close(0u32.into(), b"left");
    let _ = timeout(Duration::from_millis(250), ep.wait_idle()).await;
    result
}
async fn notices(mut rx: RecvStream, mail: &Mutex<Mail>, echo: watch::Sender<u32>) -> Result<()> {
    loop {
        let msg = Message::read(&mut rx).await?;
        if let Message(ACTIVITY, 0, text) = &msg
            && let Some(activity) = Activity::decode(text)
        {
            echo.send_replace(activity.epoch);
        }
        // A short render stall applies backpressure to this ordered stream,
        // not to datagrams, other peers, or the game thread.
        Mail::post(mail, Ok(msg)).await;
    }
}

async fn cup_stream(
    conn: &Connection,
    mail: &Mutex<Mail>,
    id: u32,
    mut epochs: watch::Receiver<u32>,
) -> Result<()> {
    let (mut tx, mut rx) = conn.accept_bi().await?;
    negotiate_cup(&mut tx, &mut rx).await?;
    let (commands, mut queue) = mpsc::channel::<(u32, String)>(16);
    let read = async {
        loop {
            let body = read_cup(&mut rx, CUP_SNAPSHOT).await?;
            let snapshot = cup::Snapshot::decode(&body).ok_or("invalid cup snapshot")?;
            if snapshot.me != id {
                return Err("wrong cup member".into());
            }
            mail.lock().unwrap().cup = Some(Cup {
                snapshot,
                commands: commands.clone(),
            });
        }
    };
    let write = async {
        while let Some((epoch, text)) = queue.recv().await {
            // Loaded may be queued immediately after publish(). QUIC orders
            // each stream separately, so wait for the relay's map echo.
            epochs.wait_for(|seen| *seen >= epoch).await?;
            send_cup(&mut tx, &text, CUP_COMMAND).await?;
        }
        Ok(())
    };
    let result = tokio::select! { result = read => result, result = write => result };
    // Reconnecting takes the tournament up again. Staying would lose it.
    // But first hear why: being removed is final.
    if timeout(Duration::from_millis(250), conn.closed())
        .await
        .is_err()
    {
        conn.close(0u32.into(), b"tournament stream ended");
    }
    result
}

async fn chat(mut tx: SendStream, mut out: mpsc::Receiver<Message>) -> Result<()> {
    while let Some(msg) = out.recv().await {
        msg.send(&mut tx).await?;
    }
    Ok(())
}

#[derive(Default)]
struct PoseSender {
    previous: Option<(Pose, u32)>,
    seq: u64,
    skip: u8,
}
impl PoseSender {
    fn sample(&mut self, local: Option<(Pose, u32)>) -> Option<(Sample, u32)> {
        // Count slots, including intentional gaps, so the playback clock
        // still sees the real cadence. Never repeat an absent local pose.
        self.seq += 1;
        let previous = std::mem::replace(&mut self.previous, local);
        let (pose, epoch) = local?;
        if previous.is_some_and(|(last, world)| {
            let advanced = Pose {
                tick: pose.tick,
                ..last
            };
            world == epoch && pose.tick >= last.tick && pose == advanced
        }) {
            if self.skip > 0 {
                self.skip -= 1;
                return None;
            }
            // Confirm a stop immediately, then send every 150 ms. Even a
            // lost heartbeat leaves another chance before the 450 ms expiry.
            self.skip = 2;
        } else {
            self.skip = 0;
        }
        let sample = Sample {
            id: 0,
            seq: self.seq,
            pose,
        };
        Some((sample, epoch))
    }
}

fn receive(bytes: &[u8], directory: bool, mail: &Mutex<Mail>, now: Instant) {
    let size = if directory {
        directory::RECORD
    } else {
        SAMPLE_BYTES
    };
    let limit = if directory { directory::BATCH } else { 1 };
    if bytes.is_empty() || bytes.len() > limit * size || !bytes.len().is_multiple_of(size) {
        return;
    }
    let mut pending = mail.lock().unwrap();
    for body in bytes.chunks_exact(size) {
        let Some((sample, from, to)) = directory::decode(body, directory) else {
            continue;
        };
        if sample.id == 0 || directory && to == 0 {
            continue;
        }
        let index = sample.id as usize % CAPACITY;
        pending.store(now, sample);
        if pending.incoming[index]
            .is_some_and(|Received(_, s)| s.id == sample.id && s.seq == sample.seq)
        {
            pending.epochs[index] = (from, to);
        }
    }
}

async fn poses(conn: &Connection, mail: &Mutex<Mail>, directory: bool) -> Result<()> {
    let mut every = interval(SEND);
    let mut sender = PoseSender::default();
    loop {
        tokio::select! {
            _ = every.tick() => {
                let local = {
                    let rtt = conn.rtt();
                    let mut shared = mail.lock().unwrap();
                    shared.latency = Some(rtt);
                    shared.local.take()
                };
                if let Some((sample, epoch)) = sender.sample(local) {
                    conn.send_datagram(directory::encode(sample, epoch, 0).into())?;
                }
                // Do not bunch sends to catch up after a scheduler stall.
                every.reset();
            }
            bytes = conn.read_datagram() => {
                let bytes = bytes?;
                receive(&bytes, directory, mail, Instant::now());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(now: Instant, seq: u64, x: f32, cut: u64) -> Received {
        Received(
            now,
            Sample {
                id: 1,
                seq,
                pose: Pose {
                    feet: [x, 0., 0.],
                    yaw: if seq == 1 { 179. } else { -179. },
                    cut,
                    tick: seq,
                    ..Default::default()
                },
            },
        )
    }
    #[test]
    fn a_frame_skips_an_unfinished_publication_without_losing_order() {
        let mail = Mutex::new(Mail::default());
        let mut worker = mail.lock().unwrap();
        worker
            .control
            .push_back(Ok(Message(JOIN, 1, "first".into())));
        assert!(Mail::take_control(&mail).is_none());
        worker
            .control
            .push_back(Ok(Message(LEAVE, 1, String::new())));
        drop(worker);
        let batch = Mail::take_control(&mail).unwrap();
        let kinds: Vec<_> = batch.into_iter().map(|e| e.unwrap().0).collect();
        assert_eq!(kinds, [JOIN, LEAVE]);
        assert!(Mail::take_control(&mail).unwrap().is_empty());
    }
    #[test]
    fn playback_preserves_speed_through_jitter_and_coalesced_arrivals() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        for delays in [[0; 8], [20, 45, 0, 40, 15, 50, 0, 25]] {
            let mut rider = Member::new(1, "rider".into());
            let arrival = |n: u64| n * 50 + delays[n as usize % delays.len()];
            let mut seq = 0;
            let mut last = None;
            for time in (0..3000).step_by(10) {
                while arrival(seq) <= time {
                    let at = arrival(seq);
                    let tick = seq * 50 / 15;
                    seq += 1;
                    // The mailbox keeps only the latest sample in a burst.
                    if arrival(seq) == at {
                        continue;
                    }
                    let mut next = item(t + ms(at), seq, (tick * 15) as f32, 0);
                    next.1.pose.tick = tick;
                    rider.accept(next);
                }
                if time >= 130 {
                    let ghost = rider.ghost(t + ms(time)).unwrap();
                    let x = ghost.pose.feet[0];
                    // 1 unit/ms, independent of the 3/3/4 tick cadence.
                    if let Some(prev) = last {
                        assert!((9.3..10.7).contains(&(x - prev)), "{time}: {prev} -> {x}");
                    }
                    let lag = time as f32 - x - delays[0] as f32;
                    assert!((95.0..115.0).contains(&lag), "{time}: {lag}");
                    assert!((ghost.velocity[0] - 1000.).abs() < 0.01);
                    last = Some(x);
                }
            }
        }
    }
    #[test]
    fn following_shortens_the_buffer_but_never_extrapolates_or_expires_early() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Member::new(1, "rider".into());
        p.accept(item(t, 1, 0., 0));
        p.accept(item(t + ms(50), 2, 50., 0));
        assert_eq!(p.ghost(t + ms(95)).unwrap().pose.feet[0], 0.);
        let x = p.follow(t + ms(95)).unwrap().pose.feet[0];
        assert!((20.0..35.0).contains(&x));
        assert_eq!(p.follow(t + ms(499)).unwrap().pose.feet[0], 50.);
        assert!(p.follow(t + ms(500)).is_none());
    }
    #[test]
    fn a_paused_simulation_can_still_turn_smoothly() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut rider = Member::new(1, "rider".into());
        for (seq, at, yaw) in [(1, 0, 179.), (2, 90, -179.), (3, 100, -177.)] {
            let mut next = item(t + ms(at), seq, 0., 0);
            next.1.pose.tick = 0;
            next.1.pose.yaw = yaw;
            rider.accept(next);
        }
        let a = rider.ghost(t + ms(125)).unwrap();
        let b = rider.ghost(t + ms(175)).unwrap();
        assert!((a.pose.yaw - 180.).abs() < 0.1);
        assert!((b.pose.yaw + 178.).abs() < 0.1);
        assert_eq!((b.velocity, b.phase), ([0.; 3], 0.));
    }
    #[test]
    fn underruns_hold_then_resume_and_expire_by_real_arrival() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Member::new(1, "rider".into());
        p.accept(item(t, 1, 0., 0));
        p.accept(item(t + ms(50), 2, 10., 0));
        assert_eq!(p.ghost(t + ms(239)).unwrap().pose.feet[0], 10.);
        p.accept(item(t + ms(240), 3, 20., 0));
        assert_eq!(p.ghost(t + ms(240)).unwrap().pose.feet[0], 10.);
        assert!((10.1..19.9).contains(&p.ghost(t + ms(265)).unwrap().pose.feet[0]));
        assert_eq!(p.ghost(t + ms(390)).unwrap().pose.feet[0], 20.);
        assert_eq!(p.ghost(t + ms(590)).unwrap().alpha, 0.5);
        assert!(p.ghost(t + ms(690)).is_none());
    }
    #[test]
    fn burst_is_bounded_and_tick_discontinuities_reset_the_segment() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Member::new(1, "rider".into());
        for seq in 1..=10 {
            p.accept(item(t, seq, seq as f32, 0));
        }
        assert_eq!(p.ghost(t + ms(150)).unwrap().pose.feet[0], 10.);
        for (seq, tick) in [(11, 0), (12, u64::MAX)] {
            let mut respawn = item(t + ms(seq * 15), seq, 40., 0);
            respawn.1.pose.tick = tick;
            p.accept(respawn);
            let ghost = p.ghost(respawn.0).unwrap();
            assert_eq!((ghost.segment, ghost.pose), (seq, respawn.1.pose));
            assert_eq!((ghost.velocity, ghost.phase), ([0.; 3], 0.));
        }
    }
    #[test]
    fn idle_heartbeat_survives_a_loss_without_replaying_absent_poses() {
        let t = Instant::now();
        let mut sender = PoseSender::default();
        let mut rider = Member::new(1, "rider".into());
        let mut sent = 0;
        for slot in 0..60 {
            let now = t + SEND * slot;
            let pose = Pose {
                tick: u64::from(slot) * 50 / 15,
                ..Default::default()
            };
            if let Some((mut sample, _)) = sender.sample(Some((pose, 1))) {
                sent += 1;
                assert_eq!(sample.seq, u64::from(slot) + 1);
                if sent != 5 {
                    sample.id = 1;
                    rider.accept(Received(now, sample));
                }
            }
            assert!(rider.ghost(now).is_some());
        }
        assert_eq!(sent, 21);
        for _ in 0..10 {
            assert!(sender.sample(None).is_none());
        }
        assert!(rider.ghost(t + SEND * 70).is_none());
    }
    #[test]
    fn idle_suppression_never_masks_turns_cuts_or_epoch_changes() {
        let mut sender = PoseSender::default();
        let mut pose = Pose {
            tick: 10,
            ..Default::default()
        };
        let mut epoch = 1;
        assert!(sender.sample(Some((pose, epoch))).is_some());
        for change in 0..8 {
            assert!(sender.sample(Some((pose, epoch))).is_some());
            pose.tick += 1;
            assert!(sender.sample(Some((pose, epoch))).is_none());
            match change {
                0 => pose.yaw += 1.,
                1 => pose.pitch -= 1.,
                2 => pose.ducked = true,
                3 => pose.feet[2] += 0.01,
                4 => pose.cut += 1,
                5 => pose.tick -= 1,
                6 => epoch += 1,
                _ => assert!(sender.sample(None).is_none()),
            }
            let (sample, world) = sender.sample(Some((pose, epoch))).unwrap();
            assert_eq!((sample.pose, world), (pose, epoch));
        }
    }
    #[test]
    fn animation_tracks_the_displayed_segment_and_resets_at_a_cut() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Member::new(1, "rider".into());
        p.accept(item(t, 1, 0., 0));
        p.accept(item(t + ms(50), 6, 13., 0));
        p.accept(item(t + ms(100), 9, 13., 0));
        let moving = p.ghost(t + ms(125)).unwrap();
        assert_eq!(moving.pose.feet[0], 6.5);
        assert!((moving.phase - 6.5 * 3. / 80.).abs() < 0.0001);
        assert!((moving.velocity[0] - 13. / 0.075).abs() < 0.001);
        let stopped = p.ghost(t + ms(175)).unwrap();
        assert_eq!(stopped.velocity, [0.; 3]);
        assert!((stopped.phase - 13. * 3. / 80.).abs() < 0.0001);
        p.accept(item(t + ms(200), 10, 300., 1));
        let cut = p.ghost(t + ms(205)).unwrap();
        assert_eq!((cut.velocity, cut.phase), ([0.; 3], 0.));
    }
    #[test]
    fn interpolation_does_not_cross_warps_loss_or_reordered_frames() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Member::new(1, "rider".into());
        p.accept(item(t, 1, 0., 0));
        p.accept(item(t + ms(50), 2, 10., 0));
        p.accept(item(t + ms(60), 1, 100., 0));
        let pose = p.ghost(t + ms(125)).unwrap().pose;
        assert_eq!(pose.feet[0], 5.);
        assert_eq!(pose.yaw, 180.);
        p.accept(item(t + ms(135), 3, 20., 1));
        assert_eq!(p.ghost(t + ms(136)).unwrap().pose.feet[0], 20.);
        p.accept(item(t + ms(145), 4, 1100., 1));
        assert_eq!(p.ghost(t + ms(150)).unwrap().pose.feet[0], 1100.);
        assert!(p.ghost(t + ms(500)).unwrap().alpha < 1.);
        assert!(p.ghost(t + ms(600)).is_none());
        p.accept(item(t + ms(700), 18, -180., 1));
        assert_eq!(p.ghost(t + ms(701)).unwrap().pose.feet[0], -180.);
    }
}
