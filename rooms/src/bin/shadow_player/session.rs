// SPDX-License-Identifier: GPL-2.0-or-later
//! One unconnected game socket, one active QUIC attempt and at most one
//! queued start. The game keeps each unique socket name until it is done.
use super::*;
use std::{
    collections::VecDeque,
    io,
    os::unix::{fs::FileTypeExt, net::UnixDatagram as Datagram},
    path::PathBuf,
};
use tokio::time::sleep;

struct Start {
    peer: PathBuf,
    hello: [u8; HELLO],
}

fn hello(data: &[u8], revision: &str) -> Option<[u8; HELLO]> {
    let bytes: [u8; HELLO] = data.try_into().ok()?;
    (matches!(
        &bytes[..10],
        b"WSL2/main/" | b"WSL2/stg1/" | b"WSL2/stg2/" | b"WSL2/stg3/"
    ) && &bytes[10..] == revision.as_bytes())
    .then_some(bytes)
}

fn present(peer: &Path) -> bool {
    fs::symlink_metadata(peer).is_ok_and(|m| m.file_type().is_socket())
}

struct Games<'a> {
    run: PathBuf,
    revision: &'a str,
    input: UnixDatagram,
    output: Datagram,
    recent: VecDeque<PathBuf>,
    queued: Option<Start>,
}

impl<'a> Games<'a> {
    fn bind(run: &Path, revision: &'a str) -> io::Result<Self> {
        let run = run.canonicalize()?;
        // Use nonblocking send_to directly. A full game queue must not stall
        // the listener or clear write readiness for the next peer.
        let output = Datagram::bind(run.join("server"))?;
        output.set_nonblocking(true)?;
        let input = UnixDatagram::from_std(output.try_clone()?)?;
        Ok(Self {
            run,
            revision,
            input,
            output,
            recent: VecDeque::new(),
            queued: None,
        })
    }

    // Return only the active peer's packets. A new start supersedes an
    // unfinished attempt (None); it never interrupts an in-flight F or X.
    async fn next(&mut self, active: Option<&Path>, buf: &mut [u8]) -> io::Result<Option<usize>> {
        loop {
            let (n, addr) = self.input.recv_from(buf).await?;
            let Some(peer) = addr.as_pathname() else {
                continue;
            };
            let data = &buf[..n];
            if active == Some(peer) {
                if matches!(data.first(), Some(b'D' | b'F' | b'X')) {
                    return Ok(Some(n));
                }
                continue;
            }
            if self.queued.as_ref().is_some_and(|s| s.peer == peer) {
                if data == b"X" {
                    self.queued = None;
                }
                continue;
            }
            let Some(hello) = hello(data, self.revision) else {
                continue;
            };
            if peer.parent() != Some(&self.run)
                || peer.file_name().is_none_or(|name| name == "server")
                || self.recent.iter().any(|p| p == peer)
                || !present(peer)
            {
                continue;
            }
            // Paths are single-use by contract. Also suppress duplicate starts
            // left in the local queue across a cancellation or connection loss.
            if self.recent.len() == 32 {
                self.recent.pop_front();
            }
            self.recent.push_back(peer.to_owned());
            self.queued = Some(Start {
                peer: peer.to_owned(),
                hello,
            });
            return Ok(None);
        }
    }

    async fn interrupted(&mut self, peer: &Path) -> io::Result<()> {
        let mut buf = [0; MAX_PACKET + 1];
        while let Some(n) = self.next(Some(peer), &mut buf).await? {
            if &buf[..n] == b"X" {
                break;
            }
        }
        Ok(())
    }

    // Continue replacing/cancelling the queued start during reliable teardown.
    async fn while_draining<T>(&mut self, wait: impl Future<Output = T>) -> io::Result<T> {
        tokio::pin!(wait);
        let mut buf = [0; MAX_PACKET + 1];
        loop {
            tokio::select! {
                packet = self.next(None, &mut buf) => { packet?; }
                result = &mut wait => return Ok(result),
            }
        }
    }

    async fn attempt(
        &mut self,
        ep: &Endpoint,
        addr: SocketAddrV4,
        pin: Cert,
        start: Start,
    ) -> Result<()> {
        let Start { peer, hello } = start;
        let mut buf = [0; MAX_PACKET + 1];
        let connect = async {
            let (conn, mut tx, mut rx) = prepare(ep, addr, pin, false, &hello).await?;
            let ready = arm(&mut tx, &mut rx, &hello).await?;
            Result::Ok((conn, tx, rx, ready))
        };
        // Dropping this future also drops the connection and streams. Never
        // retry an arm, including when R was lost or raced a local reset.
        let (conn, tx, rx, ready) = tokio::select! {
            biased;
            reset = self.interrupted(&peer) => return Ok(reset?),
            result = timeout(START, connect) => result??,
        };
        let token = &ready[1..];
        let mut cancel = ready;
        cancel[0] = b'X';
        let mut terminal_len = None;
        if self.output.send_to(&ready, &peer).is_ok() {
            loop {
                tokio::select! {
                    packet = self.next(Some(&peer), &mut buf) => {
                        let Some(n) = packet? else { break };
                        let data = &buf[..n];
                        if data == b"X" { break; }
                        if commands(data, token) {
                            conn.send_datagram(data.to_vec().into())?;
                        } else if expected_reply(data, token).is_some() {
                            terminal_len = Some(n);
                            break;
                        }
                    }
                    packet = conn.read_datagram() => {
                        let data = packet?;
                        if !acknowledgement(&data, token) {
                            return Err("bad acknowledgement".into());
                        }
                        if let Err(e) = self.output.send_to(&data, &peer)
                            && e.kind() != io::ErrorKind::WouldBlock {
                            break;
                        }
                    }
                }
            }
        }
        let terminal = terminal_len.map_or(&cancel[..], |n| &buf[..n]);
        // A dead receiver cannot confirm a cancellation. Don't leave the
        // next fresh reset queued behind the full reliable finish timeout.
        // Always preserve F: an unknown finish must not be turned into X.
        let drain = if terminal[0] == b'X' {
            Duration::from_millis(120)
        } else {
            Duration::from_secs(2)
        };
        let reply = self
            .while_draining(timeout(drain, confirm(tx, rx, token, terminal)))
            .await?;
        if let Some(sealed) = reply?? {
            self.output.send_to(&sealed, peer)?;
        }
        Ok(())
    }
}

pub(super) async fn listen(
    ep: &Endpoint,
    addr: SocketAddrV4,
    pin: Cert,
    run: &Path,
    revision: &str,
) -> Result<()> {
    let mut games = Games::bind(run, revision)?;
    println!("ready");
    loop {
        while games.queued.is_none() {
            games.next(None, &mut [0; MAX_PACKET + 1]).await?;
        }
        if let Some(start) = games.queued.take().filter(|s| present(&s.peer)) {
            let _ = timeout(
                Duration::from_secs(910),
                games.attempt(ep, addr, pin.clone(), start),
            )
            .await;
            // Allow a short release interval after X/S or disconnect and
            // bound the number of old connections in QUIC's draining state.
            games
                .while_draining(async {
                    loop {
                        sleep(Duration::from_millis(20)).await;
                        if ep.open_connections() < 16 {
                            break;
                        }
                    }
                })
                .await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;

    const REVISION: &str = "0123456789abcdef";
    const MAIN: &[u8] = b"WSL2/main/0123456789abcdef";

    #[test]
    fn hello_requires_exact_route_length_and_revision() {
        for route in ["main", "stg1", "stg2", "stg3"] {
            let data = format!("WSL2/{route}/{REVISION}");
            assert_eq!(hello(data.as_bytes(), REVISION).unwrap(), data.as_bytes());
        }
        for data in [
            &MAIN[..25],
            b"WSL2/main/0123456789abcdef\0",
            b"WSL1/main/0123456789abcdef",
            b"WSL2/main/0123456789abcdeF",
            b"WSL2/stg0/0123456789abcdef",
            b"WSL2/stg4/0123456789abcdef",
            b"WSL2/stg\xff/0123456789abcdef",
        ] {
            assert!(hello(data, REVISION).is_none());
        }
    }

    struct Run(PathBuf);
    impl Drop for Run {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn fresh_sockets_supersede_and_cancel_only_their_own_start() -> Result<()> {
        let path = PathBuf::from(format!("/tmp/shadow-session-test-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        let run = Run(path);
        let mut games = Games::bind(&run.0, REVISION)?;
        let game = |name: &str| -> io::Result<Datagram> {
            let socket = Datagram::bind(run.0.join(name))?;
            socket.connect(run.0.join("server"))?;
            socket.set_nonblocking(true)?;
            Ok(socket)
        };
        let (first, second, third) = (game("a")?, game("b")?, game("c")?);
        let mut buf = [0; MAX_PACKET + 1];
        timeout(Duration::from_secs(1), async {
            fs::create_dir(run.0.join("nested"))?;
            game("nested/outside")?.send(MAIN)?;
            first.send(MAIN)?;
            games.next(None, &mut buf).await?;
            let a = games.queued.take().unwrap();
            assert_eq!(a.peer, run.0.join("a"));

            // Another start while R is outstanding, then a newer one while
            // waiting for the old connection to finish. Only C may survive.
            first.send(b"Xwrong")?;
            second.send(MAIN)?;
            games.interrupted(&a.peer).await?;
            assert_eq!(games.queued.as_ref().unwrap().peer, run.0.join("b"));
            third.send(MAIN)?;
            games.next(None, &mut buf).await?;
            assert_eq!(games.queued.as_ref().unwrap().peer, run.0.join("c"));
            second.send(b"X")?;
            first.send(b"X")?;
            assert_eq!(games.next(Some(&a.peer), &mut buf).await?, Some(1));
            assert_eq!(games.queued.as_ref().unwrap().peer, run.0.join("c"));
            third.send(b"X")?;
            first.send(b"X")?;
            games.interrupted(&a.peer).await?;
            assert!(games.queued.is_none());

            // Stale arms, cancels and data cannot get into the next flight.
            first.send(MAIN)?;
            third.send(MAIN)?;
            let last = game("d")?;
            last.send(MAIN)?;
            games.next(None, &mut buf).await?;
            let d = games.queued.take().unwrap();
            assert_eq!(d.peer, run.0.join("d"));
            first.send(b"X")?;
            second.send(b"Dold")?;
            last.send(b"X")?;
            assert_eq!(games.next(Some(&d.peer), &mut buf).await?, Some(1));
            drop(first);
            assert!(games.output.send_to(b"old", &a.peer).is_err());
            games.output.send_to(b"new", &d.peer)?;
            assert_eq!(last.recv(&mut buf)?, 3);
            assert_eq!(&buf[..3], b"new");
            Ok::<_, io::Error>(())
        })
        .await??;
        Ok(())
    }
}
