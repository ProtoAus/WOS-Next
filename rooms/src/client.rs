// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Activity, CAPACITY, Result, Scope,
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
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

const SEND: Duration = Duration::from_millis(50);
const DELAY: Duration = Duration::from_millis(100);
const STALE: Duration = Duration::from_millis(450);
const CHAT_LINES: usize = 5;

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
    velocity: [f32; 3],
    phase: f32,
    step: f32,
}

pub struct Member {
    id: u32,
    name: String,
    samples: VecDeque<Playback>,
    segment: u64,
    activity: Activity,
}
impl Member {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn activity(&self) -> &Activity {
        &self.activity
    }
    pub fn slot(&self) -> usize {
        self.id as usize % CAPACITY
    }
    fn new(id: u32, name: String) -> Self {
        Self {
            id,
            name,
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
            velocity: [0.; 3],
            phase: 0.,
            step: 0.,
        };
        if let Some(previous) = self.samples.back() {
            let last = previous.received.1.pose;
            next.phase = previous.phase;
            let ticks = sample.pose.tick - last.tick;
            if (1..=20).contains(&ticks) {
                let delta: [f32; 3] = std::array::from_fn(|i| sample.pose.feet[i] - last.feet[i]);
                next.velocity = delta.map(|x| x / (ticks as f32 * 0.015));
                next.step = delta[0].hypot(delta[1]) / 13.;
                next.phase = (previous.phase + next.step).rem_euclid(6.);
            }
        }
        if self.samples.len() == 6 {
            self.samples.pop_front();
        }
        self.samples.push_back(next);
    }
    pub fn ghost(&self, now: Instant) -> Option<Ghost> {
        let mut frame = self.samples.back()?;
        let Received(at, last) = frame.received;
        let age = now.saturating_duration_since(at);
        if age >= STALE {
            return None;
        }
        let alpha = ((STALE - age).as_secs_f32() / 0.2).min(1.);
        let target = now.checked_sub(DELAY)?;
        let mut pose = last.pose;
        let mut phase = frame.phase;
        for (i, next) in self.samples.iter().enumerate() {
            let Received(t, sample) = next.received;
            if t > target {
                frame = next;
                phase = frame.phase;
                pose = if i == 0 {
                    sample.pose
                } else {
                    let Received(prev, earlier) = self.samples[i - 1].received;
                    let f = (target - prev).as_secs_f32() / (t - prev).as_secs_f32();
                    phase -= frame.step * (1. - f);
                    earlier.pose.between(sample.pose, f)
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

#[derive(Default)]
struct Mail {
    control: VecDeque<Event>,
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

/// Sole game-thread handle. No network wait, file access, lock wait, or
/// unbounded catch-up in frame(). Dropping the handle cancels even a handshake.
pub struct Client {
    status: Status,
    me: Option<String>,
    members: Vec<Member>,
    mail: Arc<Mutex<Mail>>,
    problem: Option<&'static str>,
    chat: tokio::sync::mpsc::Sender<Message>,
    directory: bool,
    activity: Activity,
    // Last local epoch echoed by the relay, in reliable receive order.
    received_epoch: u32,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
    lines: VecDeque<(Instant, String)>,
    muted: Vec<String>,
    next: Instant,
}
impl Client {
    pub fn connect(dir: &Path, revision: &str) -> Result<Self> {
        Self::connect_in(dir, revision, Scope::Local)
    }
    pub fn connect_in(dir: &Path, revision: &str, scope: Scope) -> Result<Self> {
        Self::start(dir, revision, scope, false)
    }
    pub fn connect_directory(dir: &Path, revision: &str, scope: Scope) -> Result<Self> {
        Self::start(dir, revision, scope, true)
    }
    fn start(dir: &Path, revision: &str, scope: Scope, directory: bool) -> Result<Self> {
        let revision = course_id(revision)?;
        let dir = dir.to_owned();
        let mail = Arc::new(Mutex::new(Mail::default()));
        let (chat, out) = tokio::sync::mpsc::channel(4);
        let (cancel, stop) = tokio::sync::oneshot::channel();
        let shared = mail.clone();
        let handle = thread::Builder::new()
            .name("surf-room".into())
            .spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    let _ =
                        rt.block_on(network(&dir, revision, scope, shared, out, stop, directory));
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
            cancel: Some(cancel),
            thread: Some(handle),
            lines: VecDeque::new(),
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
    pub fn name(&self) -> Option<&str> {
        self.me.as_deref()
    }
    pub fn members(&self) -> &[Member] {
        &self.members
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
    pub fn say(&self, text: &str) -> bool {
        self.status == Status::Online
            && (!self.directory || self.activity.epoch != 0)
            && valid_chat(text)
            && self.chat.try_send(Message(SAY, 0, text.to_owned())).is_ok()
    }
    pub fn activity(&self) -> &Activity {
        &self.activity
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
        if next.map.len() > 128 || next.gear > 3 {
            return false;
        }
        let text = next.encode();
        if Activity::decode(&text).is_none()
            || self.chat.try_send(Message(ACTIVITY, 0, text)).is_err()
        {
            return false;
        }
        if next.epoch != self.activity.epoch {
            for m in &mut self.members {
                m.samples.clear()
            }
            self.lines.clear()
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
        self.lines.push_back((now, line));
    }
    fn event(&mut self, now: Instant, Message(kind, id, text): Message) {
        match kind {
            WELCOME if self.me.is_none() => {
                self.status = Status::Online;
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
            SAY if !self.directory
                || (self.received_epoch != 0 && self.received_epoch == self.activity.epoch) =>
            {
                let from = if id == 0 {
                    self.name()
                } else {
                    self.peers().find(|m| m.id == id).map(Member::name)
                };
                if let Some(name) = from
                    && !self.muted.iter().any(|n| n == name)
                {
                    self.line(now, format!("{name}: {text}"));
                }
            }
            ACTIVITY if self.directory && id == 0 => {
                if let Some(a) = Activity::decode(&text)
                    && a.same_map(&self.activity)
                    && a.epoch == self.activity.epoch
                {
                    self.received_epoch = a.epoch;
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
            .is_some_and(|(t, _)| now.saturating_duration_since(*t) > Duration::from_secs(10))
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
            self.members.clear();
            self.me = None;
            self.lines.clear();
            return;
        }
        if self.status != Status::Online || now < self.next {
            return;
        }
        let Ok(mut mail) = self.mail.try_lock() else {
            return;
        };
        self.next = now + Duration::from_millis(8);
        mail.local = local
            .filter(|p| p.valid() && (!self.directory || self.activity.epoch != 0))
            .map(|p| (p, self.activity.epoch));
        for p in &mut self.members {
            if let Some(item) = mail.incoming[p.slot()].take() {
                if self.directory
                    && (!p.activity.same_map(&self.activity)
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

fn invitation(dir: &Path, scope: Scope) -> Result<(Endpoint, SocketAddr, [u8; 32])> {
    let bytes = invite_file(&dir.join("address"), 64, false)?;
    let addr: SocketAddr = std::str::from_utf8(&bytes)?.trim().parse()?;
    if !scope.permits(addr.ip()) || addr.port() == 0 {
        return Err("address outside the requested scope".into());
    }
    let mut roots = rustls::RootCertStore::empty();
    roots.add(invite_file(&dir.join("server.der"), 8192, false)?.into())?;
    let key = ticket(&dir.join("ticket"))?;
    let mut config = quinn::ClientConfig::with_root_certificates(Arc::new(roots))?;
    config.transport_config(transport());
    let bind = match scope {
        Scope::Local => Ipv4Addr::LOCALHOST,
        Scope::Lan => Ipv4Addr::UNSPECIFIED,
    };
    let mut ep = Endpoint::client((bind, 0).into())?;
    ep.set_default_client_config(config);
    Ok((ep, addr, key))
}

async fn network(
    dir: &Path,
    revision: [u8; 16],
    scope: Scope,
    mail: Arc<Mutex<Mail>>,
    out: tokio::sync::mpsc::Receiver<Message>,
    mut stop: tokio::sync::oneshot::Receiver<()>,
    directory: bool,
) -> Result<()> {
    let Ok((ep, addr, key)) = invitation(dir, scope) else {
        Mail::post(&mail, Err("Check invitation, scope and ticket permissions")).await;
        return Ok(());
    };
    let name = match scope {
        Scope::Local => "localhost".to_string(),
        Scope::Lan => addr.ip().to_string(),
    };
    let joining = timeout(Duration::from_secs(5), async {
        let conn = ep.connect(addr, &name)?.await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        tx.write_all(if directory { DIRECTORY } else { PROTOCOL })
            .await?;
        tx.write_all(&revision).await?;
        tx.write_all(&key).await?;
        let welcome = Message::read(&mut rx).await?;
        if welcome.0 != WELCOME {
            return Err("not admitted".into());
        }
        Mail::post(&mail, Ok(welcome)).await;
        Result::Ok((conn, tx, rx))
    });
    let (conn, tx, rx) = tokio::select! {
        _ = &mut stop => return Ok(()),
        result = joining => match result {
            Ok(Ok(session)) => session,
            failure => {
                Mail::post(&mail, Err(if failure.is_err() {
                    "No reply - check relay and UDP"
                } else {
                    "Cannot join - check invitation, room size and version"
                })).await;
                return Ok(());
            }
        },
    };
    let result = tokio::select! {
        _ = stop => Ok(()),
        result = notices(rx,&mail) => result,
        result = chat(tx,out) => result,
        result = poses(&conn, &mail,directory) => result,
    };
    conn.close(0u32.into(), b"left");
    let _ = timeout(Duration::from_millis(250), ep.wait_idle()).await;
    result
}
async fn notices(mut rx: RecvStream, mail: &Mutex<Mail>) -> Result<()> {
    loop {
        // A short render stall applies backpressure to this ordered stream,
        // not to datagrams, other peers, or the game thread.
        Mail::post(mail, Ok(Message::read(&mut rx).await?)).await;
    }
}
async fn chat(mut tx: SendStream, mut out: tokio::sync::mpsc::Receiver<Message>) -> Result<()> {
    while let Some(msg) = out.recv().await {
        msg.send(&mut tx).await?;
    }
    Ok(())
}
async fn poses(conn: &Connection, mail: &Mutex<Mail>, directory: bool) -> Result<()> {
    let mut every = interval(SEND);
    every.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut seq = 0;
    loop {
        tokio::select! {
            _ = every.tick() => {
                let pose=mail.lock().unwrap().local.take();
                if let Some((pose,epoch))=pose {
                    seq+=1;
                    conn.send_datagram(directory::encode(Sample{id:0,seq,pose},epoch,0).into())?;
                }
            }
            bytes = conn.read_datagram() => {
                if let Some((sample,from,to))=directory::decode(&bytes?,directory) {
                    let mut pending=mail.lock().unwrap();
                    let index=sample.id as usize%CAPACITY;
                    pending.store(Instant::now(),sample);
                    if pending.incoming[index].is_some_and(|Received(_,s)|s.id==sample.id&&s.seq==sample.seq){pending.epochs[index]=(from,to)}
                }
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
    fn animation_tracks_the_displayed_segment_and_resets_at_a_cut() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        let mut p = Member::new(1, "rider".into());
        p.accept(item(t, 1, 0., 0));
        p.accept(item(t + ms(50), 6, 13., 0));
        p.accept(item(t + ms(100), 9, 13., 0));
        let moving = p.ghost(t + ms(125)).unwrap();
        assert_eq!((moving.pose.feet[0], moving.phase), (6.5, 0.5));
        assert!((moving.velocity[0] - 13. / 0.075).abs() < 0.001);
        let stopped = p.ghost(t + ms(175)).unwrap();
        assert_eq!((stopped.velocity, stopped.phase), ([0.; 3], 1.));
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
