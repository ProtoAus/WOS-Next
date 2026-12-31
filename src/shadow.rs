// SPDX-License-Identifier: GPL-2.0-or-later
//! One opt-in live attempt. The local helper sends commands to the invited
//! operator, independently of chat and poses. Loss never changes the simulation.
use crate::{
    console::Console,
    pack::{Result, check},
};
use std::{
    fs, io,
    os::unix::{fs::PermissionsExt, net::UnixDatagram},
    path::Path,
    time::{Duration, Instant},
};
use wosnext::simulation::Cmd;

pub(crate) fn directory<'a>(
    args: &'a [String],
    request: Option<&crate::capture::Request>,
) -> Result<Option<&'a Path>> {
    let mut flags = args
        .iter()
        .enumerate()
        .filter(|(_, s)| *s == "--shadow-dir");
    let Some((i, _)) = flags.next() else {
        return Ok(None);
    };
    let dir = args.get(i + 1).map_or("", String::as_str);
    check(
        flags.next().is_none()
            && !dir.is_empty()
            && !dir.starts_with('-')
            && request.is_some_and(|r| r.route == wosnext::commands::Route::MAIN),
        "use --capture-main NEW.wosc --shadow-dir PRIVATE_DIR for a live attempt",
    )?;
    Ok(Some(Path::new(dir)))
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

struct Channel {
    socket: UnixDatagram,
    nonce: [u8; 16],
    latest: usize,
    ack: usize,
    ring: [Frame; LIMIT],
    progress: Instant,
    repair: Instant,
    last: Option<u32>,
    sent_finish: bool,
}

impl Channel {
    // Called after loading and before initializing the input clock. Only the
    // arm exchange may wait. All packet operations in the game are nonblocking.
    fn arm(directory: &Path) -> Result<Self> {
        let meta = fs::symlink_metadata(directory)?;
        check(
            meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
            "need private shadow directory",
        )?;
        let directory = directory.canonicalize()?;
        let address = directory.join(format!("player-{}", std::process::id()));
        let socket = UnixDatagram::bind(&address)?;
        let result = (|| -> Result<[u8; 16]> {
            socket.connect(directory.join("server"))?;
            socket.set_read_timeout(Some(Duration::from_secs(1)))?;
            socket.set_write_timeout(Some(Duration::from_millis(100)))?;
            socket.send(concat!("WSL1/main/", env!("COURSE_ID")).as_bytes())?;
            let mut reply = [0; 18];
            check(
                socket.recv(&mut reply)? == 17 && reply[0] == b'R',
                "shadow arm failed",
            )?;
            Ok(reply[1..17].try_into()?)
        })();
        let _ = fs::remove_file(address);
        let nonce = result?;
        socket.set_nonblocking(true)?;
        let now = Instant::now();
        Ok(Self {
            socket,
            nonce,
            latest: 0,
            ack: 0,
            ring: [[0; 24]; LIMIT],
            progress: now,
            repair: now,
            last: None,
            sent_finish: false,
        })
    }
    fn send(&self, kind: u8, data: &[u8]) -> io::Result<()> {
        let mut packet = [0; 21 + BATCH * 24];
        packet[0] = kind;
        packet[1..17].copy_from_slice(&self.nonce);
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
        if self.latest.is_multiple_of(2) || finish.is_some() {
            self.range(self.latest.saturating_sub(BATCH), self.latest)?;
        }
        Ok(())
    }
    fn poll(&mut self) -> Result<bool> {
        let now = Instant::now();
        for _ in 0..16 {
            let mut data = [0; 22];
            let n = match self.socket.recv(&mut data) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                result => result?,
            };
            check(n >= 17 && data[1..17] == self.nonce, "shadow session")?;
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

#[derive(Default)]
pub(crate) struct Shadow {
    live: Option<Channel>,
    pub label: Option<&'static str>,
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
    fn status(&mut self, c: &mut Console, status: &'static str) {
        c.log(status);
        self.label = Some(status);
    }
    pub fn cancel(&mut self, c: &mut Console) {
        if let Some(ch) = self.live.take() {
            if ch.sent_finish {
                self.status(c, "Shadow status unknown - check receipt");
            } else {
                let _ = ch.send(b'X', &[]);
                self.status(c, "Receipt interrupted - local only");
            }
        }
    }
    pub fn sample(&mut self, c: &mut Console, view: [f32; 2], cmd: &Cmd, finish: Option<u32>) {
        if let Some(ch) = &mut self.live
            && ch.submit(frame(view, cmd), finish).is_err()
        {
            self.cancel(c)
        }
    }
    pub fn poll(&mut self, c: &mut Console) {
        let Some(ch) = &mut self.live else { return };
        match ch.poll() {
            Ok(true) => {
                self.live = None;
                self.status(c, "Receipt sealed - check result separately");
            }
            Ok(false) => (),
            Err(_) => self.cancel(c),
        }
    }
    // Only on explicit shutdown or map retirement, never during a tick. Allow
    // a completed capture to seal even if we exit before its last ACK arrives.
    pub fn close(&mut self, c: &mut Console) {
        let start = Instant::now();
        while self.live.as_ref().is_some_and(|ch| ch.last.is_some())
            && start.elapsed() < Duration::from_millis(600)
        {
            self.poll(c);
            if self.live.is_some() {
                std::thread::sleep(Duration::from_millis(2))
            }
        }
        self.cancel(c);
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
                nonce: [7; 16],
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
    fn explicit_single_main_invitation_only() {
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
            Some(Path::new("folder"))
        );
        assert!(directory(&a[..1], Some(&request)).is_err());
        assert!(directory(&args("--shadow-dir x --shadow-dir y"), Some(&request)).is_err());
        request.route = Route::stage(1).unwrap();
        assert!(directory(&a, Some(&request)).is_err());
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
        assert!(!ch.poll().unwrap());
        assert!(!ch.sent_finish);
        ch.repair = Instant::now() - REPAIR;
        assert!(!ch.poll().unwrap());
        assert_eq!(receiver.recv(&mut packet).unwrap(), 45);
        assert_eq!(&packet[17..21], &2u32.to_le_bytes());
        reply(&receiver, b'A', &3u32.to_le_bytes());
        assert!(!ch.poll().unwrap());
        assert_eq!(receiver.recv(&mut packet).unwrap(), 25);
        assert_eq!(packet[0], b'F');
        reply(&receiver, b'S', &[]);
        assert!(ch.poll().unwrap());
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
            assert!(ch.poll().is_err());
        }
    }
    #[test]
    fn cancel_is_terminal_and_a_lost_finish_ack_is_not_a_rejection() {
        for finished in [false, true] {
            let (mut ch, receiver) = pair();
            ch.sent_finish = finished;
            let mut shadow = Shadow {
                live: Some(ch),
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
}
