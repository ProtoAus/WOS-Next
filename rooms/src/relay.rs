// SPDX-License-Identifier: GPL-2.0-or-later
//! A directory groups players by BSP. Anonymous access requires explicit opt-in.
use super::{
    Activity, cup,
    directory::{self, ACTIVITY, DIRECTORY},
};
use super::{CAPACITY, Result, Scope, transport, wire::*};
use quinn::{Connection, Endpoint, RecvStream, SendStream, rustls::pki_types::PrivatePkcs8KeyDer};
use std::{
    collections::{HashMap, HashSet},
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio::{
    sync::{Semaphore, mpsc},
    time::timeout,
};

mod arenas;
mod cups;
mod linked;
mod ranks;
mod streams;

// Static invitations and guest sessions have fixed, reserved names. A linked
// ticket and its display name may both change between connections.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Identity {
    Named(String),
    Linked([u8; 12]),
}
#[derive(Clone)]
struct Member {
    identity: Identity,
    name: String,
    roster: Option<String>,
}
impl Member {
    fn named(name: String) -> Self {
        Self {
            identity: Identity::Named(name.clone()),
            name,
            roster: None,
        }
    }
    // Both seats must opt in through the trusted resolver. A peer cannot
    // submit this control: ordinary activity requires a numeric epoch.
    fn label_for(&self, recipient: &Self, id: u32) -> Option<Message> {
        recipient.roster.as_ref()?;
        Some(Message(
            ACTIVITY,
            id,
            format!("seat {}", self.roster.as_ref()?),
        ))
    }
}

struct Peer {
    id: u32,
    member: Member,
    conn: Connection,
    control: mpsc::Sender<Message>,
    cup: Option<cups::Feed>,
    arena: Option<arenas::Feed>,
    ranks: Option<ranks::Feed>,
    activity: Activity,
    pose: Option<(Instant, Sample)>,
    pending: bool,
    far_sent: Option<Instant>,
}
impl Peer {
    fn send(&self, msg: Message) {
        if self.control.try_send(msg).is_err() {
            // Not 1: that means removed, and the game would stay away.
            self.conn.close(0u32.into(), b"slow reader");
        }
    }
}
#[derive(Default)]
struct Room {
    invites: Vec<([u8; 32], String)>,
    guests: Option<Guests>,
    peers: Vec<Peer>,
    linked_socket: Option<PathBuf>,
    linked_names: HashMap<[u8; 12], String>,
    muted: HashSet<Identity>,
    banned: HashSet<Identity>,
    generation: u32,
    capacity: usize,
    directory: bool,
    referee: cup::Referee,
    arenas: [Option<std::sync::mpsc::SyncSender<()>>; 2],
    dirty: Arc<tokio::sync::Notify>,
}
type Shared = Arc<Mutex<Room>>;

// Never recycle a guest name during a relay lifetime. After a restart the
// random session prefix keeps a previous mute from targeting a new player.
struct Guests {
    prefix: String,
    keys: HashMap<[u8; 32], String>,
    /// What they call themselves, by the name above. Moderation keeps to that.
    shown: HashMap<String, String>,
    joins: Rate,
}
impl Guests {
    fn admit(&mut self, token: [u8; 32]) -> Result<String> {
        if let Some(name) = self.keys.get(&token) {
            return Ok(name.clone());
        }
        if self.keys.len() >= 4096 || !self.joins.take(Instant::now()) {
            return Err("guest limit".into());
        }
        let name = format!("{}{}", self.prefix, self.keys.len() + 1);
        self.keys.insert(token, name.clone());
        Ok(name)
    }
}
async fn authenticate(room: &Shared, prefix: &[u8], token: [u8; 32]) -> Result<Member> {
    let socket = {
        let mut room = room.lock().unwrap();
        if room.directory && prefix == directory::GUEST {
            let full = room.peers.len() >= room.capacity;
            let guests = room.guests.as_mut().ok_or("guests disabled")?;
            if full && !guests.keys.contains_key(&token) {
                return Err("room full".into());
            }
            let mut member = Member::named(guests.admit(token)?);
            if let Some(name) = guests.shown.get(&member.name) {
                member.name.clone_from(name);
            }
            return Ok(member);
        }
        let protocol = if room.directory { DIRECTORY } else { PROTOCOL };
        if prefix != protocol {
            return Err("different course".into());
        }
        // Keep even banned static tickets local. A guest key replayed under
        // the private prefix is not a candidate for linked admission either.
        if let Some((_, name)) = room
            .invites
            .iter()
            .find(|(key, _)| bool::from(key.ct_eq(&token)))
        {
            return Ok(Member::named(name.clone()));
        }
        if !room.directory
            || room
                .guests
                .as_ref()
                .is_some_and(|g| g.keys.contains_key(&token))
        {
            return Err("no invitation".into());
        }
        room.linked_socket.clone().ok_or("no invitation")?
    };
    linked::resolve(&socket, &token)
        .await
        .ok_or_else(|| "no invitation".into())
}

impl Room {
    fn set_linked_socket(&mut self, scope: Scope, socket: &Path) -> Result<()> {
        if !cfg!(unix) || scope != Scope::Internet || !self.directory || !socket.is_absolute() {
            return Err(
                "linked access requires an Internet directory and absolute Unix socket path".into(),
            );
        }
        self.linked_socket = Some(socket.to_owned());
        Ok(())
    }
    // Recheck moderation, conflicts and capacity together after any socket IO
    // or reconnect delay. Never reserve an alias for a failed admission.
    fn reserve(&mut self, member: &Member) -> Result<Option<u32>> {
        if self.banned.contains(&member.identity) {
            return Err("removed".into());
        }
        if self
            .peers
            .iter()
            .any(|p| p.member.identity == member.identity)
        {
            return Ok(None);
        }
        if let Identity::Linked(handle) = &member.identity
            && (self
                .invites
                .iter()
                .any(|(_, n)| n.eq_ignore_ascii_case(&member.name))
                || self
                    .linked_names
                    .iter()
                    .any(|(h, n)| h != handle && n.eq_ignore_ascii_case(&member.name))
                || (self.linked_names.len() >= 4096 && !self.linked_names.contains_key(handle)))
        {
            return Err("no invitation".into());
        }
        // A full lobby still has room for racers who are on their way back.
        let others = self
            .referee
            .expected()
            .filter(|who| **who != member.identity)
            .count()
            .min(self.capacity / 2);
        if self.peers.len() + others >= self.capacity {
            return Err("room full".into());
        }
        let slot = (0..self.capacity)
            .find(|s| self.peers.iter().all(|p| p.id as usize % CAPACITY != *s))
            .ok_or("room full")?;
        self.generation = self
            .generation
            .checked_add(CAPACITY as u32)
            .ok_or("room exhausted")?;
        if let Identity::Linked(handle) = &member.identity {
            self.linked_names.insert(*handle, member.name.clone());
        }
        Ok(Some(self.generation + slot as u32))
    }
    fn join(
        &mut self,
        member: Member,
        conn: Connection,
        control: mpsc::Sender<Message>,
    ) -> Result<Option<u32>> {
        let Some(id) = self.reserve(&member)? else {
            return Ok(None);
        };
        let client = Peer {
            id,
            member,
            conn,
            control,
            cup: None,
            arena: None,
            ranks: None,
            activity: Activity::default(),
            pose: None,
            pending: false,
            far_sent: None,
        };
        client.send(Message(WELCOME, id, client.member.name.clone()));
        for other in &self.peers {
            client.send(Message(JOIN, other.id, other.member.name.clone()));
            if let Some(label) = other.member.label_for(&client.member, other.id) {
                client.send(label);
            }
            if other.activity.epoch != 0 {
                client.send(Message(ACTIVITY, other.id, other.activity.encode()))
            }
            other.send(Message(JOIN, id, client.member.name.clone()));
            if let Some(label) = client.member.label_for(&other.member, id) {
                other.send(label);
            }
        }
        self.peers.push(client);
        Ok(Some(id))
    }
    fn leave(&mut self, id: u32) {
        self.leave_cup(id);
        self.peers.retain(|p| p.id != id);
        for p in &self.peers {
            p.send(Message(LEAVE, id, String::new()));
        }
    }
    /// A guest under the name they chose. Everybody sees them leave and come
    /// back with it at once: the oldest clients understand that too.
    fn show_as(&mut self, id: u32, name: &str) -> bool {
        let Some(i) = self.peers.iter().position(|p| p.id == id) else {
            return false;
        };
        let Identity::Named(own) = self.peers[i].member.identity.clone() else {
            return false;
        };
        let same = |n: &str| n.eq_ignore_ascii_case(name);
        let Some(guests) = self
            .guests
            .as_mut()
            .filter(|g| g.keys.values().any(|n| *n == own))
        else {
            return false;
        };
        if self.peers[i].member.name == name {
            return true;
        }
        if !valid_name(name)
            || self.invites.iter().any(|(_, n)| same(n))
            || guests.shown.iter().any(|(who, n)| *who != own && same(n))
        {
            return false;
        }
        guests.shown.insert(own, name.into());
        self.peers[i].member.name = name.into();
        let peer = &self.peers[i];
        for other in self.peers.iter().filter(|p| p.id != id) {
            other.send(Message(LEAVE, id, String::new()));
            other.send(Message(JOIN, id, name.into()));
            if peer.activity.epoch != 0 {
                other.send(Message(ACTIVITY, id, peer.activity.encode()));
            }
        }
        true
    }
    /// Guests never pass for a linked player, here now or earlier.
    fn linked_as(&self, name: &str) -> bool {
        let stem = |n: &str| n.rsplit_once('-').map_or(n.len(), |(s, _)| s.len());
        self.linked_names
            .values()
            .any(|n| n[..stem(n)].eq_ignore_ascii_case(name))
    }
    fn admin(&mut self, action: &str, name: &str) {
        let shown = self.guests.iter().flat_map(|g| &g.shown);
        let own = shown.into_iter().find(|(_, n)| *n == name);
        let own = own.map(|(own, _)| own.clone());
        let name = own.as_deref().unwrap_or(name);
        let identity = if let Some((handle, _)) = self.linked_names.iter().find(|(_, n)| *n == name)
        {
            Identity::Linked(*handle)
        } else if self
            .guests
            .as_ref()
            .is_some_and(|g| g.keys.values().any(|n| n == name))
            || self.invites.iter().any(|(_, n)| n == name)
        {
            Identity::Named(name.into())
        } else {
            return;
        };
        match action {
            "mute" => {
                self.muted.insert(identity);
            }
            "unmute" => {
                self.muted.remove(&identity);
            }
            "kick" | "ban" => {
                self.referee.expel(&identity, Instant::now());
                if let Some(p) = self.peers.iter().find(|p| p.member.identity == identity) {
                    p.conn.close(1u32.into(), b"removed");
                }
                if action == "ban" {
                    self.banned.insert(identity);
                }
            }
            _ => (),
        }
    }
}

/// Token bucket also applies to traffic that would otherwise be coalesced.
struct Rate {
    credit: f64,
    per_second: f64,
    burst: f64,
    at: Instant,
}
impl Rate {
    fn new(per_second: f64, burst: f64) -> Self {
        Self {
            credit: burst,
            per_second,
            burst,
            at: Instant::now(),
        }
    }
    fn take(&mut self, now: Instant) -> bool {
        self.credit = (self.credit
            + now.saturating_duration_since(self.at).as_secs_f64() * self.per_second)
            .min(self.burst);
        self.at = now;
        if self.credit < 1. {
            return false;
        }
        self.credit -= 1.;
        true
    }
}

async fn texts(room: &Shared, id: u32, mut rx: RecvStream) -> Result<()> {
    let mut chat = Rate::new(1., 3.);
    let mut traffic = Rate::new(4., 8.);
    // Route announcements must not consume the chat allowance.
    let mut activity = Rate::new(4., 8.);
    loop {
        let Message(kind, who, text) = Message::read(&mut rx).await?;
        let now = Instant::now();
        let allowed = if kind == ACTIVITY {
            activity.take(now)
        } else {
            traffic.take(now)
        };
        if (who != 0 && kind != DIRECT) || !allowed {
            return Err("bad control".into());
        }
        let mut room = room.lock().unwrap();
        if room.directory && kind == ACTIVITY {
            let next = Activity::decode(&text).ok_or("invalid map activity")?;
            if let Some(mode) = next.arena_mode() {
                room.admit_arena(id, mode)?;
            }
            let p = room.peers.iter_mut().find(|p| p.id == id).ok_or("left")?;
            if next.epoch < p.activity.epoch
                || (next.epoch == p.activity.epoch && !next.same_map(&p.activity))
            {
                return Err("stale activity".into());
            }
            if next.epoch != p.activity.epoch {
                // Chat for the previous map precedes this marker. No new map
                // chat can be queued ahead of it under the room lock.
                p.send(Message(ACTIVITY, 0, text.clone()));
                p.pose = None;
                p.pending = false;
                p.far_sent = None;
                if let Some(arena) = &mut p.arena {
                    arena.inputs.clear();
                }
            }
            p.activity = next;
            for p in room.peers.iter().filter(|p| p.id != id) {
                p.send(Message(ACTIVITY, id, text.clone()))
            }
            continue;
        }
        if kind != SAY && !(room.directory && matches!(kind, GLOBAL | DIRECT)) {
            return Err("unexpected control".into());
        }
        let from = room.peers.iter().find(|p| p.id == id).ok_or("left")?;
        if room.muted.contains(&from.member.identity) || !chat.take(now) {
            from.send(Message(NOTICE, 0, "Chat paused".into()));
            continue;
        }
        if kind == DIRECT {
            // A target is a membership generation, not a reusable seat.
            if let Some(to) = room.peers.iter().find(|p| p.id == who && p.id != id) {
                to.send(Message(DIRECT, id, text.clone()));
                from.send(Message(SENT, who, text));
            } else {
                from.send(Message(NOTICE, 0, "Player left; message not sent".into()));
            }
            continue;
        }
        for p in &room.peers {
            if kind == SAY && room.directory && !from.activity.same_map(&p.activity) {
                continue;
            }
            p.send(Message(kind, if p.id == id { 0 } else { id }, text.clone()));
        }
    }
}
// A scheduler pause up to the six-second idle limit can release six seconds
// of normal 20 Hz poses at once. Pace the output separately from this limit.
fn pose_limit() -> Rate {
    Rate::new(60., 128.)
}
async fn forward(room: &Shared, id: u32, conn: &Connection) -> Result<()> {
    let mut last = 0;
    let mut hard = pose_limit();
    let mut pace = Rate::new(21., 4.);
    loop {
        let bytes = conn.read_datagram().await?;
        let now = Instant::now();
        if !hard.take(now) {
            return Err("pose rate".into());
        }
        let mut room = room.lock().unwrap();
        let (mut sample, world, recipient) =
            directory::decode(&bytes, room.directory).ok_or("pose")?;
        let source = room.peers.iter_mut().find(|p| p.id == id).ok_or("left")?;
        if recipient != 0
            || world != source.activity.epoch
            || source.activity.arena_mode().is_some()
            || sample.id != 0
            || sample.seq <= last
            || !pace.take(now)
        {
            continue;
        }
        sample.id = id;
        last = sample.seq;
        if world != 0 {
            source.pose = Some((now, sample));
            source.pending = true;
            room.dirty.notify_one();
        } else {
            let bytes = bytes::Bytes::from(sample.encode());
            for p in room.peers.iter().filter(|p| p.id != id) {
                let _ = p.conn.send_datagram(bytes.clone());
            }
        }
    }
}
mod fanout;

async fn write(mut tx: SendStream, mut queue: mpsc::Receiver<Message>) -> Result<()> {
    while let Some(msg) = queue.recv().await {
        msg.send(&mut tx).await?;
    }
    Ok(())
}

async fn session(
    incoming: quinn::Connecting,
    room: Shared,
    course: [u8; 16],
    handshake: Option<tokio::sync::OwnedSemaphorePermit>,
) -> Result<()> {
    let (conn, tx, rx, member) = timeout(Duration::from_secs(4), async {
        let conn = incoming.await?;
        let (tx, mut rx) = conn.accept_bi().await?;
        let mut prefix = [0; PROTOCOL.len()];
        let mut version = [0; 16];
        let mut key = [0; 32];
        rx.read_exact(&mut prefix).await?;
        rx.read_exact(&mut version).await?;
        rx.read_exact(&mut key).await?;
        if version != course {
            conn.close(super::VERSION.into(), b"different version");
            return Err("different course".into());
        }
        let member = match authenticate(&room, &prefix, key).await {
            Ok(member) => member,
            Err(e) => {
                if matches!(e.to_string().as_str(), "room full" | "guest limit") {
                    conn.close(super::FULL.into(), b"full");
                }
                return Err(e);
            }
        };
        Result::Ok((conn, tx, rx, member))
    })
    .await??;
    let (send, queue) = mpsc::channel(128);
    let refuse = |why: &(dyn std::error::Error + Send + Sync)| match why.to_string().as_str() {
        "room full" => conn.close(super::FULL.into(), b"full"),
        "removed" => conn.close(1u32.into(), b"removed"),
        _ => (),
    };
    let first = room
        .lock()
        .unwrap()
        .join(member.clone(), conn.clone(), send.clone())
        .inspect_err(|e| refuse(e.as_ref()))?;
    let id = if let Some(id) = first {
        id
    } else {
        // An old QUIC close can arrive after a quick reconnect. Wait once,
        // without holding the room lock; never displace the active session.
        tokio::select! {
            _ = conn.closed() => return Ok(()),
            _ = tokio::time::sleep(Duration::from_millis(450)) => (),
        }
        let second = room
            .lock()
            .unwrap()
            .join(member, conn.clone(), send)
            .inspect_err(|e| refuse(e.as_ref()))?;
        let Some(id) = second else {
            // After a crash the old session lasts until its idle timeout. Say
            // so: this one is worth another try, unlike a bad invitation.
            conn.close(super::STILL_HERE.into(), b"already present");
            return Err("already present".into());
        };
        id
    };
    drop(handshake);
    let (directory, streams) = {
        let room = room.lock().unwrap();
        let arenas = room.arenas.iter().any(Option::is_some);
        let streams = u32::from(arenas) + u32::from(room.referee.ranked());
        (room.directory, streams)
    };
    tokio::select! {
        _ = conn.closed() => (),
        _ = texts(&room,id,rx) => (),
        _ = write(tx,queue) => (),
        _ = forward(&room,id,&conn) => (),
        never = optional_stream(cups::offer(&room, id, &conn)), if directory => never,
        never = optional_stream(streams::accept(&room, id, &conn, streams)), if directory && streams != 0 => never,
    }
    room.lock().unwrap().leave(id);
    conn.close(0u32.into(), b"left");
    Ok(())
}

pub struct Relay {
    ep: Endpoint,
    room: Shared,
    revision: [u8; 16],
    scope: Scope,
}
impl Relay {
    /// Call inside a Tokio runtime. Loopback unless explicitly using bind_in.
    pub fn bind(dir: &Path, addr: SocketAddr, revision: &str) -> Result<Self> {
        Self::with_capacity(dir, addr, revision, super::DEFAULT_SIZE)
    }
    pub fn with_capacity(
        dir: &Path,
        addr: SocketAddr,
        revision: &str,
        capacity: usize,
    ) -> Result<Self> {
        Self::bind_in(dir, addr, revision, capacity, Scope::Local)
    }
    pub fn bind_in(
        dir: &Path,
        addr: SocketAddr,
        revision: &str,
        capacity: usize,
        scope: Scope,
    ) -> Result<Self> {
        if !scope.permits(addr.ip()) {
            return Err("bind address outside the requested scope".into());
        }
        if scope == Scope::Internet && scope.address(dir)? != addr {
            return Err("bind the public address and port provisioned for this directory".into());
        }
        Self::listen(dir, addr, revision, capacity, scope)
    }
    /// Server-side IPv4 destination NAT only. Keep the pinned public endpoint,
    /// Internet admission and public source checks even on a private socket.
    pub fn bind_forwarded(
        dir: &Path,
        public: SocketAddr,
        local: Ipv4Addr,
        revision: &str,
        capacity: usize,
    ) -> Result<Self> {
        if !public.is_ipv4() || public.port() < 1024 || Scope::Internet.address(dir)? != public {
            return Err("expected the provisioned public IPv4 and unprivileged port".into());
        }
        if !local.is_private() {
            return Err("expected a private RFC 1918 relay address".into());
        }
        let addr = SocketAddr::from((local, public.port()));
        Self::listen(dir, addr, revision, capacity, Scope::Internet)
    }
    fn listen(
        dir: &Path,
        addr: SocketAddr,
        revision: &str,
        capacity: usize,
        scope: Scope,
    ) -> Result<Self> {
        if !(2..=CAPACITY).contains(&capacity) {
            return Err("room size must be 2 to 32".into());
        }
        let revision = course_id(revision)?;
        let mut room = Room {
            capacity,
            ..Room::default()
        };
        for item in fs::read_dir(dir.join("members"))? {
            let item = item?;
            let name = item.file_name().into_string().map_err(|_| "invalid name")?;
            let token = ticket(&item.path())?;
            if !valid_name(&name)
                || room.invites.len() >= CAPACITY
                || room
                    .invites
                    .iter()
                    .any(|(k, n)| n.eq_ignore_ascii_case(&name) || *k == token)
            {
                return Err("invalid or duplicate invitation".into());
            }
            room.invites.push((token, name));
        }
        if room.invites.is_empty() {
            return Err("no members".into());
        }
        let key = PrivatePkcs8KeyDer::from(invite_file(&dir.join("key.der"), 4096, true)?);
        let cert = invite_file(&dir.join("server.der"), 8192, false)?.into();
        let mut server = quinn::ServerConfig::with_single_cert(vec![cert], key.into())?;
        server
            .transport_config(transport(false))
            .migration(false)
            .max_incoming(capacity + 8)
            .incoming_buffer_size(8192)
            .incoming_buffer_size_total(512 * 1024);
        let ep = Endpoint::server(server, addr)?;
        Ok(Self {
            ep,
            room: Arc::new(Mutex::new(room)),
            revision,
            scope,
        })
    }
    /// Explicitly select the incompatible directory protocol before serving.
    /// All competitions on this directory use operator-supplied simulations.
    /// Never accept a checker executable or an asset root from a room member.
    pub fn verify_cups(self, checker: &Path, maps: &Path) -> Result<Self> {
        let mut room = self.room.lock().unwrap();
        if !room.directory {
            return Err("Verified cups require a directory".into());
        }
        room.referee.verify(checker, maps, self.revision)?;
        drop(room);
        Ok(self)
    }
    /// Keep ratings and medals of verified cups in this file.
    pub fn rank_cups(&self, results: &Path) -> Result<()> {
        let mut room = self.room.lock().unwrap();
        if !room.directory {
            return Err("Rankings require a directory".into());
        }
        room.referee.rank(results)
    }
    pub fn directory(self) -> Self {
        self.room.lock().unwrap().directory = true;
        self
    }
    /// Trust only a host-configured inbox socket, never a client profile.
    pub fn allow_linked(self, socket: &Path) -> Result<Self> {
        self.room
            .lock()
            .unwrap()
            .set_linked_socket(self.scope, socket)?;
        Ok(self)
    }
    /// Opt in at server startup only. Never infer this from a client packet.
    pub fn allow_guests(self) -> Result<Self> {
        let mut room = self.room.lock().unwrap();
        if self.scope != Scope::Internet
            || !room.directory
            || room.guests.is_some()
            || room
                .invites
                .iter()
                .any(|(_, name)| name.to_ascii_lowercase().starts_with("guest"))
        {
            return Err(
                "guest access requires an Internet directory with Guest names reserved".into(),
            );
        }
        let mut salt = [0; 3];
        getrandom::fill(&mut salt).map_err(|_| "cannot initialize guest access")?;
        room.guests = Some(Guests {
            prefix: format!("Guest{:02x}{:02x}{:02x}-", salt[0], salt[1], salt[2]),
            keys: Default::default(),
            shown: Default::default(),
            joins: Rate::new(2., 32.),
        });
        drop(room);
        Ok(self)
    }
    pub fn address(&self) -> std::io::Result<SocketAddr> {
        self.ep.local_addr()
    }
    pub fn command(&self, line: &str) {
        if let Some((action, name)) = line.trim().split_once(' ') {
            self.room.lock().unwrap().admin(action, name);
        }
    }
    /// On an operator-requested shutdown give QUIC a bounded opportunity to
    /// deliver close packets, rather than making every client time out.
    pub async fn shutdown(&self) {
        self.ep.close(0u32.into(), b"room closed");
        let _ = timeout(Duration::from_millis(750), self.ep.wait_idle()).await;
    }
    pub async fn serve(&self) {
        let internet = self.scope == Scope::Internet;
        let directory = self.room.lock().unwrap().directory;
        if internet && !directory {
            return;
        }
        const EXTRA: usize = 8;
        let max = self.room.lock().unwrap().capacity + EXTRA;
        let limit = Arc::new(Semaphore::new(max));
        let handshakes = Arc::new(Semaphore::new(EXTRA));
        let mut pump = std::pin::pin!(fanout::run(&self.room));
        let mut clock = std::pin::pin!(cups::clock(&self.room));
        while let Some(conn) = tokio::select! {
            c = self.ep.accept() => c,
            _ = &mut pump => None,
            _ = &mut clock, if directory => None,
        } {
            if !self.scope.permits(conn.remote_address().ip()) {
                conn.ignore();
                continue;
            }
            if self.scope != Scope::Local && !conn.remote_address_validated() {
                let _ = conn.retry();
                continue;
            }
            let Ok(permit) = limit.clone().try_acquire_owned() else {
                conn.refuse();
                continue;
            };
            // Count draining QUIC connections too. Accept synchronously so the
            // next iteration sees this connection even before its task runs.
            let handshake = if internet {
                let Ok(slot) = handshakes.clone().try_acquire_owned() else {
                    conn.refuse();
                    continue;
                };
                if self.ep.open_connections() >= max {
                    conn.refuse();
                    continue;
                }
                Some(slot)
            } else {
                None
            };
            let Ok(conn) = conn.accept() else { continue };
            let room = self.room.clone();
            let revision = self.revision;
            tokio::spawn(async move {
                let _permit = permit;
                let _ = session(conn, room, revision, handshake).await;
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_delayed_burst_of_normal_poses_does_not_end_the_session() {
        let mut limit = pose_limit();
        let mut pace = Rate::new(21., 4.);
        let now = Instant::now();
        for i in 0..120 {
            assert!(limit.take(now));
            assert_eq!(pace.take(now), i < 4);
        }
        let next = now + Duration::from_millis(50);
        assert!(limit.take(next) && pace.take(next));
        assert!((0..20).any(|_| !limit.take(next)));
    }
    #[test]
    fn chat_burst_is_bounded_and_refills() {
        let mut rate = Rate::new(1., 3.);
        let start = Instant::now();
        for _ in 0..3 {
            assert!(rate.take(start));
        }
        assert!(!rate.take(start));
        assert!(!rate.take(start + Duration::from_millis(999)));
        assert!(rate.take(start + Duration::from_secs(1)));
    }
}
