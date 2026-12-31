// SPDX-License-Identifier: GPL-2.0-or-later
//! One private, in-memory Anubis room. The relay has no game or map loader.
use super::{CAPACITY, Result, Scope, transport, wire::*};
use quinn::{Connection, Endpoint, RecvStream, SendStream, rustls::pki_types::PrivatePkcs8KeyDer};
use std::{
    collections::HashSet,
    fs,
    net::SocketAddr,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio::{
    sync::{Semaphore, mpsc},
    time::timeout,
};

struct Peer {
    id: u32,
    name: String,
    conn: Connection,
    control: mpsc::Sender<Message>,
}
impl Peer {
    fn send(&self, msg: Message) {
        if self.control.try_send(msg).is_err() {
            self.conn.close(1u32.into(), b"slow reader");
        }
    }
}
#[derive(Default)]
struct Room {
    invites: Vec<([u8; 32], String)>,
    peers: Vec<Peer>,
    muted: HashSet<String>,
    generation: u32,
    capacity: usize,
}
type Shared = Arc<Mutex<Room>>;

impl Room {
    fn join(
        &mut self,
        token: [u8; 32],
        conn: Connection,
        control: mpsc::Sender<Message>,
    ) -> Result<Option<u32>> {
        let name = self
            .invites
            .iter()
            .find(|(key, _)| bool::from(key.ct_eq(&token)))
            .map(|(_, name)| name.clone())
            .ok_or("no invitation")?;
        if self.peers.iter().any(|p| p.name == name) {
            return Ok(None);
        }
        let slot = (0..self.capacity)
            .find(|s| self.peers.iter().all(|p| p.id as usize % CAPACITY != *s))
            .ok_or("room full")?;
        self.generation = self
            .generation
            .checked_add(CAPACITY as u32)
            .ok_or("room exhausted")?;
        let id = self.generation + slot as u32;
        let client = Peer {
            id,
            name: name.clone(),
            conn,
            control,
        };
        client.send(Message(WELCOME, id, name.clone()));
        for other in &self.peers {
            client.send(Message(JOIN, other.id, other.name.clone()));
            other.send(Message(JOIN, id, name.clone()));
        }
        self.peers.push(client);
        Ok(Some(id))
    }
    fn leave(&mut self, id: u32) {
        self.peers.retain(|p| p.id != id);
        for p in &self.peers {
            p.send(Message(LEAVE, id, String::new()));
        }
    }
    fn admin(&mut self, action: &str, name: &str) {
        if !self.invites.iter().any(|(_, n)| n == name) {
            return;
        }
        match action {
            "mute" => {
                self.muted.insert(name.to_owned());
            }
            "unmute" => {
                self.muted.remove(name);
            }
            "kick" | "ban" => {
                if action == "ban" {
                    self.invites.retain(|(_, n)| n != name);
                }
                if let Some(p) = self.peers.iter().find(|p| p.name == name) {
                    p.conn.close(1u32.into(), b"removed");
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
    loop {
        let Message(kind, who, text) = Message::read(&mut rx).await?;
        let now = Instant::now();
        if kind != SAY || who != 0 || !traffic.take(now) {
            return Err("bad chat".into());
        }
        let room = room.lock().unwrap();
        let from = room.peers.iter().find(|p| p.id == id).ok_or("left")?;
        if room.muted.contains(&from.name) || !chat.take(now) {
            from.send(Message(NOTICE, 0, "Chat paused".into()));
            continue;
        }
        for p in &room.peers {
            p.send(Message(SAY, if p.id == id { 0 } else { id }, text.clone()));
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
        let mut sample = Sample::decode(&bytes).ok_or("pose")?;
        if sample.id != 0 || sample.seq <= last || !pace.take(now) {
            continue;
        }
        sample.id = id;
        last = sample.seq;
        let mut data: Option<bytes::Bytes> = None;
        let room = room.lock().unwrap();
        for p in room.peers.iter().filter(|p| p.id != id) {
            // The default datagram API evicts older queued samples under load.
            let bytes = data.get_or_insert_with(|| sample.encode().into());
            let _ = p.conn.send_datagram(bytes.clone());
        }
    }
}
async fn write(mut tx: SendStream, mut queue: mpsc::Receiver<Message>) -> Result<()> {
    while let Some(msg) = queue.recv().await {
        msg.send(&mut tx).await?;
    }
    Ok(())
}

async fn session(incoming: quinn::Incoming, room: Shared, course: [u8; 16]) -> Result<()> {
    let (conn, tx, rx, token) = timeout(Duration::from_secs(4), async {
        let conn = incoming.await?;
        let (tx, mut rx) = conn.accept_bi().await?;
        let mut prefix = [0; PROTOCOL.len()];
        let mut version = [0; 16];
        let mut key = [0; 32];
        rx.read_exact(&mut prefix).await?;
        rx.read_exact(&mut version).await?;
        rx.read_exact(&mut key).await?;
        if prefix != PROTOCOL || version != course {
            return Err("different course".into());
        }
        Result::Ok((conn, tx, rx, key))
    })
    .await??;
    let (send, queue) = mpsc::channel(128);
    let first = room
        .lock()
        .unwrap()
        .join(token, conn.clone(), send.clone())?;
    let id = if let Some(id) = first {
        id
    } else {
        // An old QUIC close can arrive after a quick reconnect. Wait once,
        // without holding the room lock; never displace the active session.
        tokio::select! {
            _ = conn.closed() => return Ok(()),
            _ = tokio::time::sleep(Duration::from_millis(450)) => (),
        }
        room.lock()
            .unwrap()
            .join(token, conn.clone(), send)?
            .ok_or("already present")?
    };
    tokio::select! {
        _ = conn.closed() => (),
        _ = texts(&room,id,rx) => (),
        _ = write(tx,queue) => (),
        _ = forward(&room,id,&conn) => (),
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
        if !(2..=CAPACITY).contains(&capacity) {
            return Err("room size must be 2 to 32".into());
        }
        if !scope.permits(addr.ip()) {
            return Err("use a loopback address or --lan with a private IPv4 address".into());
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
            .transport_config(transport())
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
    pub fn address(&self) -> std::io::Result<SocketAddr> {
        self.ep.local_addr()
    }
    pub fn command(&self, line: &str) {
        if let Some((action, name)) = line.trim().split_once(' ') {
            self.room.lock().unwrap().admin(action, name);
        }
    }
    pub async fn serve(&self) {
        let limit = Arc::new(Semaphore::new(self.room.lock().unwrap().capacity + 8));
        while let Some(conn) = self.ep.accept().await {
            if !self.scope.permits(conn.remote_address().ip()) {
                conn.ignore();
                continue;
            }
            if self.scope == Scope::Lan && !conn.remote_address_validated() {
                let _ = conn.retry();
                continue;
            }
            let Ok(permit) = limit.clone().try_acquire_owned() else {
                conn.refuse();
                continue;
            };
            let room = self.room.clone();
            let revision = self.revision;
            tokio::spawn(async move {
                let _permit = permit;
                let _ = session(conn, room, revision).await;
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
