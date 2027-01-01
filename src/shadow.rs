// SPDX-License-Identifier: GPL-2.0-or-later
//! Opt-in live attempts. The local helper sends commands to the invited
//! operator, independently of chat and poses. Loss never changes the simulation.
use crate::{
    console::Console,
    pack::{Result, check},
};
use std::{
    fs, io,
    os::unix::{fs::PermissionsExt, net::UnixDatagram},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use wosnext::{commands::Route, simulation::Cmd};

#[derive(Debug, PartialEq)]
pub(crate) enum Invitation<'a> {
    Once(&'a Path),
    Session(&'a Path),
}

pub(crate) fn directory<'a>(
    args: &'a [String],
    request: Option<&crate::capture::Request>,
) -> Result<Option<Invitation<'a>>> {
    let mut flags = args
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s.as_str(), "--shadow-dir" | "--live-session-dir"));
    let Some((i, flag)) = flags.next() else {
        return Ok(None);
    };
    let dir = args.get(i + 1).map_or("", String::as_str);
    check(flags.next().is_none(), "choose just one live mode")?;
    check(
        !dir.is_empty() && !dir.starts_with('-'),
        "expected PRIVATE_DIR",
    )?;
    let dir = Path::new(dir);
    if flag == "--live-session-dir" {
        check(
            request.is_some(),
            "--live-session-dir needs --capture-main NEW.wosc or --capture-stage N NEW.wosc",
        )?;
        Ok(Some(Invitation::Session(dir)))
    } else {
        check(
            request.is_some_and(|r| r.route == Route::MAIN),
            "use --capture-main NEW.wosc --shadow-dir PRIVATE_DIR for a live attempt",
        )?;
        Ok(Some(Invitation::Once(dir)))
    }
}

const LIMIT: usize = 40;
// The newest pair plus two redundant pairs, independent of the repair timer.
const BATCH: usize = 6;
const WAIT: Duration = Duration::from_millis(425);
const REPAIR: Duration = Duration::from_millis(65);

type Frame = [u8; 24];

// Serialize the same post-device command that just passed Capture::sample.
// No player state, clock, PB or save slot enters a command packet.
fn frame([pitch, yaw]: [f32; 2], cmd: &Cmd) -> Frame {
    let mut data = [0; 24];
    for (i, v) in [cmd.forward, cmd.side, cmd.up, pitch, yaw]
        .into_iter()
        .enumerate()
    {
        data[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    data[20] = (cmd.jump | cmd.duck << 1 | cmd.walk << 2) as u8;
    data
}

enum Arm {
    Deferred(Route),
    Pending,
    Ready([u8; 16]),
}

struct Channel {
    socket: UnixDatagram,
    address: PathBuf,
    arm: Arm,
    latest: usize,
    ack: usize,
    ring: [Frame; LIMIT],
    progress: Instant,
    repair: Instant,
    last: Option<u32>,
    sent_finish: bool,
}

impl Drop for Channel {
    fn drop(&mut self) {
        // The session helper uses send_to even after the arm reply.
        let _ = fs::remove_file(&self.address);
    }
}

impl Channel {
    fn bind(directory: &Path) -> Result<Self> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let meta = fs::symlink_metadata(directory)?;
        check(
            meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
            "need private shadow directory",
        )?;
        let directory = directory.canonicalize()?;
        let address = directory.join(format!(
            "player-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let socket = UnixDatagram::bind(&address)?;
        let now = Instant::now();
        let channel = Self {
            socket,
            address,
            arm: Arm::Pending,
            latest: 0,
            ack: 0,
            ring: [[0; 24]; LIMIT],
            progress: now,
            repair: now,
            last: None,
            sent_finish: false,
        };
        channel.socket.set_nonblocking(true)?;
        channel.socket.connect(directory.join("server"))?;
        Ok(channel)
    }
    // Legacy one-shot only, before the input clock starts.
    fn arm(directory: &Path) -> Result<Self> {
        let mut ch = Self::bind(directory)?;
        ch.socket.set_nonblocking(false)?;
        ch.socket.set_read_timeout(Some(Duration::from_secs(1)))?;
        ch.socket
            .set_write_timeout(Some(Duration::from_millis(100)))?;
        ch.socket
            .send(concat!("WSL1/main/", env!("COURSE_ID")).as_bytes())?;
        check(ch.ready()?, "shadow arm timeout")?;
        ch.socket.set_nonblocking(true)?;
        Ok(ch)
    }
    fn hello(&mut self, route: Route) -> Result<()> {
        let name = if route == Route::MAIN {
            "main".to_owned()
        } else {
            format!("stg{}", route.start())
        };
        self.socket
            .send(format!("WSL2/{name}/{}", env!("COURSE_ID")).as_bytes())?;
        self.arm = Arm::Pending;
        Ok(())
    }
    fn armed(&self) -> bool {
        matches!(self.arm, Arm::Ready(_))
    }
    fn ready(&mut self) -> Result<bool> {
        let mut reply = [0; 18];
        let n = match self.socket.recv(&mut reply) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(false),
            result => result?,
        };
        check(n == 17 && reply[0] == b'R', "shadow arm failed")?;
        self.arm = Arm::Ready(reply[1..17].try_into()?);
        self.progress = Instant::now();
        self.repair = self.progress;
        // No prefix can have wrapped: submit applies the same window before R.
        for start in (0..self.latest).step_by(BATCH) {
            self.range(start, (start + BATCH).min(self.latest))?;
        }
        Ok(true)
    }
    fn cancel(&self) -> &'static str {
        if self.sent_finish {
            return "Shadow status unknown - check receipt";
        }
        match self.arm {
            Arm::Deferred(_) => (), // No request reached the helper.
            Arm::Pending => {
                let _ = self.socket.send(b"X");
            }
            Arm::Ready(_) => {
                let _ = self.send(b'X', &[]);
            }
        }
        "Receipt interrupted - local only"
    }
    fn send(&self, kind: u8, data: &[u8]) -> io::Result<()> {
        let mut packet = [0; 21 + BATCH * 24];
        packet[0] = kind;
        let Arm::Ready(nonce) = self.arm else {
            unreachable!()
        };
        packet[1..17].copy_from_slice(&nonce);
        packet[17..17 + data.len()].copy_from_slice(data);
        self.socket.send(&packet[..17 + data.len()])?;
        Ok(())
    }
    fn range(&self, start: usize, end: usize) -> io::Result<()> {
        let mut data = [0; 4 + BATCH * 24];
        data[..4].copy_from_slice(&(start as u32).to_le_bytes());
        for i in start..end {
            let offset = 4 + 24 * (i - start);
            data[offset..offset + 24].copy_from_slice(&self.ring[i % LIMIT]);
        }
        self.send(b'D', &data[..4 + 24 * (end - start)])
    }
    fn submit(&mut self, input: Frame, finish: Option<u32>) -> Result<()> {
        check(
            self.last.is_none() && self.latest - self.ack < LIMIT,
            "shadow backlog",
        )?;
        self.ring[self.latest % LIMIT] = input;
        self.latest += 1;
        self.last = finish;
        if self.armed() && (self.latest.is_multiple_of(2) || finish.is_some()) {
            self.range(self.latest.saturating_sub(BATCH), self.latest)?;
        }
        Ok(())
    }
    fn poll(&mut self, can_start: bool) -> Result<bool> {
        if !self.armed() {
            check(self.progress.elapsed() < WAIT, "shadow arm timeout")?;
            if let Arm::Deferred(route) = self.arm {
                if !can_start {
                    return Ok(false);
                }
                self.hello(route)?;
            }
            if !self.ready()? {
                return Ok(false);
            }
        }
        let Arm::Ready(nonce) = self.arm else {
            unreachable!()
        };
        let now = Instant::now();
        for _ in 0..16 {
            let mut data = [0; 22];
            let n = match self.socket.recv(&mut data) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                result => result?,
            };
            check(n >= 17 && data[1..17] == nonce, "shadow session")?;
            if self.sent_finish && data[0] == b'S' && n == 17 {
                return Ok(true);
            }
            check(n == 21 && data[0] == b'A', "shadow ack")?;
            let count = u32::from_le_bytes(data[17..21].try_into()?) as usize;
            check(count <= self.latest, "shadow ack ahead")?;
            if count > self.ack {
                self.ack = count;
                self.progress = now;
                self.repair = now;
            }
        }
        check(now.duration_since(self.progress) < WAIT, "shadow timeout")?;
        if self.ack < self.latest && now.duration_since(self.repair) >= REPAIR {
            self.range(self.ack, (self.ack + 4).min(self.latest))?;
            self.repair = now;
        }
        if let Some(claim) = self.last
            && self.ack == self.latest
            && !self.sent_finish
        {
            let mut data = [0; 8];
            data[0..4].copy_from_slice(&(self.latest as u32).to_le_bytes());
            data[4..].copy_from_slice(&claim.to_le_bytes());
            self.send(b'F', &data)?;
            self.sent_finish = true;
            self.progress = now;
        }
        Ok(false)
    }
}

const FINISHING: &str = "Finish - awaiting receipt";
pub(crate) const SEALED: &str = "Receipt sealed - replay check pending";

#[derive(Default)]
pub(crate) struct Shadow {
    live: Option<Channel>,
    finishing: Option<Channel>,
    pub label: Option<&'static str>,
}
impl Drop for Shadow {
    fn drop(&mut self) {
        // Early returns (e.g. a failed render) can bypass normal shutdown.
        for ch in [&self.live, &self.finishing].into_iter().flatten() {
            ch.cancel();
        }
    }
}
impl Shadow {
    pub fn arm(&mut self, directory: &Path, c: &mut Console) {
        self.live = Channel::arm(directory).ok();
        self.status(
            c,
            if self.live.is_some() {
                "Live shadow: sharing main run inputs"
            } else {
                "Local only - receiver unavailable"
            },
        );
    }
    pub fn begin(&mut self, directory: &Path, route: Route, c: &mut Console) {
        self.live = Channel::bind(directory).ok().and_then(|mut ch| {
            // A hello supersedes a run *until* its F. Keep the new prefix
            // locally while we await the previous run's last data ACK.
            if self.can_start() {
                ch.hello(route).ok()?;
            } else {
                ch.arm = Arm::Deferred(route);
            }
            Some(ch)
        });
        self.status(
            c,
            if self.live.is_some() {
                "Arming live receipt"
            } else {
                "Local only - receiver unavailable"
            },
        );
    }
    fn can_start(&self) -> bool {
        self.finishing.as_ref().is_none_or(|old| old.sent_finish)
    }
    fn status(&mut self, c: &mut Console, status: &'static str) {
        c.log(status);
        self.label = Some(status);
    }
    pub fn cancel(&mut self, c: &mut Console) {
        if let Some(ch) = self.live.take() {
            self.status(c, ch.cancel());
        }
    }
    pub fn sample(&mut self, c: &mut Console, view: [f32; 2], cmd: &Cmd, finish: Option<u32>) {
        let Some(ch) = &mut self.live else { return };
        if ch.submit(frame(view, cmd), finish).is_err() {
            self.cancel(c);
        } else if finish.is_some() {
            // A reset can arrive before the last ACK or seal. Keep that socket
            // separate so no new commands or cancellation reach the old run.
            if let Some(old) = self.finishing.take() {
                c.log(old.cancel());
            }
            self.finishing = self.live.take();
            self.status(c, FINISHING);
        }
    }
    pub fn poll(&mut self, c: &mut Console) {
        if let Some(ch) = &mut self.finishing {
            let result = match ch.poll(true) {
                Ok(true) => Some(SEALED),
                Ok(false) => None,
                Err(_) => Some(ch.cancel()),
            };
            if let Some(result) = result {
                self.finishing = None;
                if self.label == Some(FINISHING) {
                    self.status(c, result);
                } else {
                    c.log(result);
                }
            }
        }
        let can_start = self.can_start();
        if let Some(ch) = &mut self.live {
            let pending = !ch.armed();
            if ch.poll(can_start).is_err() {
                self.cancel(c);
            } else if pending && ch.armed() {
                self.status(c, "Live - sharing run inputs");
            }
        }
    }
    // Only on explicit shutdown or map retirement, never during a tick.
    pub fn close(&mut self, c: &mut Console) {
        self.cancel(c);
        let start = Instant::now();
        while self.finishing.is_some() && start.elapsed() < Duration::from_millis(600) {
            self.poll(c);
            if self.finishing.is_some() {
                std::thread::sleep(Duration::from_millis(2))
            }
        }
        if let Some(ch) = self.finishing.take() {
            self.status(c, ch.cancel());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wosnext::commands::{Input, MAPS, Route, Tape};

    fn pair() -> (Channel, UnixDatagram) {
        let (socket, receiver) = UnixDatagram::pair().unwrap();
        socket.set_nonblocking(true).unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let now = Instant::now();
        (
            Channel {
                socket,
                address: PathBuf::new(),
                arm: Arm::Ready([7; 16]),
                latest: 0,
                ack: 0,
                ring: [[0; 24]; LIMIT],
                progress: now,
                repair: now,
                last: None,
                sent_finish: false,
            },
            receiver,
        )
    }
    fn reply(receiver: &UnixDatagram, kind: u8, body: &[u8]) {
        receiver
            .send(&[&[kind][..], &[7; 16], body].concat())
            .unwrap();
    }
    #[test]
    fn one_shot_is_main_only_and_sessions_need_a_single_invitation() {
        use crate::capture::Request;
        let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(directory(&[], None).unwrap(), None);
        let a = args("--shadow-dir folder");
        let mut request = Request {
            route: Route::MAIN,
            path: "give.wosc".into(),
        };
        assert!(directory(&a, None).is_err());
        assert_eq!(
            directory(&a, Some(&request)).unwrap(),
            Some(Invitation::Once(Path::new("folder")))
        );
        assert!(directory(&a[..1], Some(&request)).is_err());
        assert!(directory(&args("--shadow-dir x --shadow-dir y"), Some(&request)).is_err());
        for flag in [
            "--live-session-dir",
            "--live-session-dir x --shadow-dir y",
            "--live-session-dir x --live-session-dir y",
        ] {
            assert!(directory(&args(flag), Some(&request)).is_err());
        }
        let session = args("--live-session-dir socket");
        assert!(directory(&session, None).is_err());
        assert!(directory(&session, Some(&request)).is_ok());
        request.route = Route::stage(1).unwrap();
        assert!(directory(&a, Some(&request)).is_err());
        assert_eq!(
            directory(&session, Some(&request)).unwrap(),
            Some(Invitation::Session(Path::new("socket")))
        );
    }
    #[test]
    fn commands_match_the_local_strict_recording() {
        let mut cmd = Cmd::native_defaults();
        cmd.forward = 211.25;
        cmd.side = -383.;
        cmd.up = -450.;
        cmd.jump = 1;
        cmd.walk = 1;
        let view = [-15., 249.25];
        let input = Input::capture(view, &cmd).unwrap();
        let bytes = Tape {
            map: &MAPS[0],
            route: Route::MAIN,
            from: None,
            inputs: vec![input; 2],
            elapsed_ticks: 1,
        }
        .encode()
        .unwrap();
        assert_eq!(frame(view, &cmd), &bytes[36..60]);
    }
    #[test]
    fn only_the_complete_prefix_can_finish_and_seal() {
        let (mut ch, receiver) = pair();
        let mut packet = [0; 200];
        for n in 0..3 {
            ch.submit([n; 24], (n == 2).then_some(2)).unwrap();
        }
        assert_eq!(receiver.recv(&mut packet).unwrap(), 21 + 2 * 24);
        assert_eq!(receiver.recv(&mut packet).unwrap(), 21 + 3 * 24);
        assert_eq!(&packet[69..93], &[2; 24]);
        reply(&receiver, b'A', &2u32.to_le_bytes());
        assert!(!ch.poll(true).unwrap());
        assert!(!ch.sent_finish);
        ch.repair = Instant::now() - REPAIR;
        assert!(!ch.poll(true).unwrap());
        assert_eq!(receiver.recv(&mut packet).unwrap(), 45);
        assert_eq!(&packet[17..21], &2u32.to_le_bytes());
        reply(&receiver, b'A', &3u32.to_le_bytes());
        assert!(!ch.poll(true).unwrap());
        assert_eq!(receiver.recv(&mut packet).unwrap(), 25);
        assert_eq!(packet[0], b'F');
        reply(&receiver, b'S', &[]);
        assert!(ch.poll(true).unwrap());
    }
    #[test]
    fn early_seal_wrong_session_or_future_ack_never_credit_a_run() {
        for packet in [
            [&[b'S'][..], &[7; 16]].concat(),
            [&[b'A'][..], &[9; 16], &[0; 4]].concat(),
            [&[b'A'][..], &[7; 16], &1u32.to_le_bytes()].concat(),
        ] {
            let (mut ch, receiver) = pair();
            receiver.send(&packet).unwrap();
            assert!(ch.poll(true).is_err());
        }
    }
    #[test]
    fn cancel_is_terminal_and_a_lost_finish_ack_is_not_a_rejection() {
        for finished in [false, true] {
            let (mut ch, receiver) = pair();
            ch.sent_finish = finished;
            let mut shadow = Shadow {
                live: Some(ch),
                finishing: None,
                label: None,
            };
            let mut c = Console::new("surf_anubis", true);
            shadow.cancel(&mut c);
            assert!(shadow.live.is_none());
            if finished {
                assert!(shadow.label.unwrap().contains("unknown"));
            } else {
                let mut buf = [0; 18];
                assert_eq!(receiver.recv(&mut buf).unwrap(), 17);
                assert_eq!(buf[0], b'X');
            }
        }
    }

    #[test]
    fn pending_prefix_is_bounded_and_sent_from_tick_zero_only_after_ready() {
        let (mut ch, receiver) = pair();
        ch.arm = Arm::Pending;
        for i in 0..LIMIT {
            ch.submit([i as u8; 24], None).unwrap();
        }
        assert!(ch.submit([255; 24], None).is_err());
        assert!(!ch.poll(true).unwrap());
        reply(&receiver, b'R', &[]);
        assert!(!ch.poll(true).unwrap());
        for start in (0..LIMIT).step_by(BATCH) {
            let mut packet = [0; 200];
            let n = receiver.recv(&mut packet).unwrap();
            assert_eq!(packet[0], b'D');
            assert_eq!(&packet[1..17], &[7; 16]);
            assert_eq!(&packet[17..21], &(start as u32).to_le_bytes());
            assert_eq!(n, 21 + 24 * BATCH.min(LIMIT - start));
            for (i, input) in packet[21..n].chunks_exact(24).enumerate() {
                assert_eq!(input, &[(start + i) as u8; 24]);
            }
        }
    }

    #[test]
    fn fresh_socket_and_route_after_cancel_timeout_or_receiver_loss() -> Result<()> {
        use std::os::unix::fs::DirBuilderExt;
        let dir = std::env::temp_dir().join(format!("wos-shadow-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let mut c = Console::new("surf_anubis", true);
        let mut shadow = Shadow::default();
        shadow.begin(&dir, Route::MAIN, &mut c);
        assert!(shadow.live.is_none());
        let server = UnixDatagram::bind(dir.join("server"))?;
        server.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut seen = Vec::new();
        let mut packet = [0; 200];
        for (n, name) in ["main", "stg1", "stg2", "stg3"].into_iter().enumerate() {
            let route = if n == 0 {
                Route::MAIN
            } else {
                Route::stage(n as u32)?
            };
            shadow.begin(&dir, route, &mut c);
            let (size, peer) = server.recv_from(&mut packet)?;
            let path = peer.as_pathname().unwrap();
            assert!(path.exists() && !seen.contains(&path.to_owned()));
            seen.push(path.to_owned());
            assert_eq!(
                &packet[..size],
                format!("WSL2/{name}/{}", env!("COURSE_ID")).as_bytes()
            );
            shadow.poll(&mut c);
            match n {
                0 => shadow.cancel(&mut c),
                1 => {
                    shadow.live.as_mut().unwrap().progress = Instant::now() - WAIT;
                    shadow.poll(&mut c);
                }
                _ => {
                    server.send_to(&[&b"R"[..], &[7; 16]].concat(), path)?;
                    shadow.poll(&mut c);
                    assert!(path.exists());
                    shadow.cancel(&mut c);
                }
            }
            assert!(shadow.live.is_none() && !path.exists());
            let (size, from) = server.recv_from(&mut packet)?;
            assert_eq!(from.as_pathname(), Some(path));
            assert_eq!(packet[0], b'X');
            assert_eq!(size, if n < 2 { 1 } else { 17 });
        }
        drop(server);
        fs::remove_file(dir.join("server"))?;
        fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn next_attempt_does_not_cancel_or_inherit_an_outstanding_finish() {
        let (old, receiver) = pair();
        let mut c = Console::new("surf_anubis", true);
        let mut shadow = Shadow {
            live: Some(old),
            finishing: None,
            label: None,
        };
        let cmd = Cmd::native_defaults();
        shadow.sample(&mut c, [0.; 2], &cmd, None);
        shadow.sample(&mut c, [0.; 2], &cmd, Some(1));
        let mut packet = [0; 200];
        assert_eq!(receiver.recv(&mut packet).unwrap(), 21 + 48);
        shadow.cancel(&mut c);
        let (mut new, next) = pair();
        new.arm = Arm::Deferred(Route::MAIN);
        shadow.live = Some(new);
        shadow.status(&mut c, "Arming live receipt");
        shadow.sample(&mut c, [1.; 2], &cmd, None);
        shadow.poll(&mut c);
        next.set_nonblocking(true).unwrap();
        assert_eq!(
            next.recv(&mut packet).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        reply(&receiver, b'A', &2u32.to_le_bytes());
        shadow.poll(&mut c);
        assert_eq!(receiver.recv(&mut packet).unwrap(), 25);
        assert_eq!(packet[0], b'F');
        let size = next.recv(&mut packet).unwrap();
        assert_eq!(
            &packet[..size],
            concat!("WSL2/main/", env!("COURSE_ID")).as_bytes()
        );
        reply(&receiver, b'S', &[]);
        reply(&next, b'R', &[]);
        shadow.poll(&mut c);
        assert!(shadow.finishing.is_none());
        assert!(shadow.label.unwrap().starts_with("Live"));
        assert_eq!(next.recv(&mut packet).unwrap(), 45);
        assert_eq!(&packet[21..45], &frame([1.; 2], &cmd));
    }
}
