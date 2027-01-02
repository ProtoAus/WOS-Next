// SPDX-License-Identifier: GPL-2.0-or-later
//! Only an operator-supplied local checker and exact map opt the server in.
//! A separate process per match keeps BSP loading and native mover state off
//! the QUIC loop. Never interpret a map or executable from a peer.
use std::{
    env, io,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use surf_rooms::{
    arena::{Driver, Mode, Seat, Snapshot, codec, pipe},
    relay::Relay,
};

pub(super) fn configure(relay: Relay) -> io::Result<Relay> {
    let checker = env::var_os("WOS_ARENA_CHECKER");
    let map = env::var_os("WOS_ARENA_MAP");
    if checker.is_none() && map.is_none() {
        return Ok(relay);
    }
    let (Some(checker), Some(map)) = (checker, map) else {
        return Err(io::Error::other(
            "set both WOS_ARENA_CHECKER and WOS_ARENA_MAP",
        ));
    };
    let open = |mode| Worker::open(mode, Path::new(&checker), Path::new(&map));
    Ok(relay.arenas([Box::new(open(Mode::Battle)?), Box::new(open(Mode::Bomb)?)]))
}

struct Worker {
    child: Child,
    mode: Mode,
    request: mpsc::SyncSender<Vec<u8>>,
    response: mpsc::Receiver<Vec<u8>>,
    io: Option<thread::JoinHandle<()>>,
}
impl Worker {
    fn open(mode: Mode, checker: &Path, map: &Path) -> io::Result<Self> {
        if !checker.is_absolute() || !map.is_absolute() {
            return Err(io::Error::other("arena paths must be absolute"));
        }
        let mut child = Command::new(checker)
            .arg("--arena-worker")
            .arg(mode.key())
            .arg(map)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (send, request) = mpsc::sync_channel::<Vec<u8>>(1);
        let (response, recv) = mpsc::sync_channel(1);
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let mut worker = Self {
            child,
            mode,
            request: send,
            response: recv,
            io: None,
        };
        worker.io = Some(
            thread::Builder::new()
                .name(format!("{}-pipe", mode.key()))
                .spawn(move || {
                    // First frame is the readiness check, then one frame per tick.
                    while let Ok(b) = pipe::read(&mut output) {
                        if response.try_send(b).is_err() {
                            break;
                        }
                        let Ok(next) = request.recv() else { break };
                        if next.is_empty() || pipe::write(&mut input, &next).is_err() {
                            break;
                        }
                    }
                })?,
        );
        if worker.receive(30)? != pipe::READY {
            return Err(io::Error::other("incompatible arena checker"));
        }
        Ok(worker)
    }
    fn receive(&self, seconds: u64) -> io::Result<Vec<u8>> {
        self.response
            .recv_timeout(Duration::from_secs(seconds))
            .map_err(|_| io::Error::other("arena checker stopped responding"))
    }
}
impl Driver for Worker {
    fn tick(&mut self, seats: &[Seat]) -> io::Result<Snapshot> {
        self.request
            .try_send(codec::encode_seats(seats))
            .map_err(|_| io::Error::other("arena checker unavailable"))?;
        Snapshot::decode(&self.receive(2)?)
            .filter(|s| s.mode == self.mode)
            .ok_or_else(|| io::Error::other("invalid arena worker reply"))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.request.try_send(Vec::new());
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(io) = self.io.take() {
            let _ = io.join();
        }
    }
}
