// SPDX-License-Identifier: GPL-2.0-or-later
//! Run with `bash rooms/tools/quality.sh`. Real QUIC over isolated loopback;
//! the per-direction impairment schedule is fixed, not the host's scheduling.
#![cfg(feature = "relay")]

use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    io::ErrorKind,
    net::{SocketAddr, UdpSocket},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use surf_rooms::{Activity, Client, Ghost, Pose, Scope, Status, relay::Relay};
use tokio::time::sleep;

const REV: &str = "0123456789abcdef";
const UP: usize = 0;
const DOWN: usize = 1;

#[derive(Default)]
struct Flow {
    packets: usize,
    bytes: usize,
    drops: usize,
}

// One socket per client: both the client and the relay see a stable loopback
// address. Count each encrypted UDP payload once, at ingress, including loss.
struct Link {
    socket: UdpSocket,
    relay: SocketAddr,
    client: Option<SocketAddr>,
    queue: BinaryHeap<Reverse<(Instant, SocketAddr, Vec<u8>)>>,
    delay_ms: u64,
    jitter_ms: u64,
    flow: [Flow; 2],
    block: [bool; 2],
}

impl Link {
    fn new(relay: SocketAddr, delay_ms: u64, jitter_ms: u64) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        Self {
            socket,
            relay,
            client: None,
            queue: BinaryHeap::new(),
            delay_ms,
            jitter_ms,
            flow: Default::default(),
            block: [false; 2],
        }
    }

    fn pump(&mut self) {
        let mut buf = [0; 65536];
        loop {
            let (n, from) = match self.socket.recv_from(&mut buf) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                result => result.unwrap(),
            };
            let (dir, to) = if from == self.relay {
                (DOWN, self.client.unwrap())
            } else {
                assert_eq!(*self.client.get_or_insert(from), from);
                (UP, self.relay)
            };
            let flow = &mut self.flow[dir];
            flow.packets += 1;
            flow.bytes += n;
            if self.block[dir] || flow.packets.is_multiple_of(23) {
                flow.drops += 1;
                continue;
            }
            let jitter = (flow.packets as u64 * 37 + dir as u64 * 13) % (2 * self.jitter_ms + 1);
            let due =
                Instant::now() + Duration::from_millis(self.delay_ms - self.jitter_ms + jitter);
            self.queue.push(Reverse((due, to, buf[..n].to_vec())));
        }
        while let Some(Reverse((due, _, _))) = self.queue.peek()
            && *due <= Instant::now()
        {
            let Reverse((_, to, bytes)) = self.queue.pop().unwrap();
            self.socket.send_to(&bytes, to).unwrap();
        }
    }
}

struct Session {
    links: [Link; 2],
    riders: [Client; 2],
    start: Instant,
    cut: u64,
}

impl Session {
    fn ghost(&self, viewer: usize) -> Option<Ghost> {
        self.riders[viewer].peers().next()?.ghost(Instant::now())
    }

    async fn until(&mut self, phase: &str, mut done: impl FnMut(&Self, Duration) -> bool) {
        let start = Instant::now();
        loop {
            for _ in 0..5 {
                for link in &mut self.links {
                    link.pump();
                }
                sleep(Duration::from_millis(1)).await;
            }
            let now = Instant::now();
            let ms = (now - self.start).as_millis() as u64;
            for c in &mut self.riders {
                // Encode the source time on X, warp on Y and map epoch on Z.
                // A blended warp or a delayed previous-map datagram is visible
                // even if it survives for just one rendered frame.
                let epoch = c.activity().epoch;
                c.frame(
                    now,
                    (epoch != 0).then_some(Pose {
                        tick: ms / 15,
                        cut: self.cut,
                        feet: [ms as f32, self.cut as f32 * 256., epoch as f32],
                        ..Pose::default()
                    }),
                );
                assert_ne!(c.status(), Status::Offline, "{phase}: {:?}", c.problem());
                for m in c.members() {
                    let local = c.activity();
                    let remote = m.activity();
                    let same = local.epoch != 0
                        && remote.epoch != 0
                        && local.map == remote.map
                        && local.build == remote.build;
                    assert_eq!(c.peers().count(), usize::from(same), "{phase}");
                    if let Some(g) = m.ghost(now) {
                        assert!(same, "{phase}: wrong-map ghost");
                        assert_eq!(g.pose.feet[2], remote.epoch as f32, "{phase}: old epoch");
                        assert_eq!(
                            g.pose.feet[1],
                            g.pose.cut as f32 * 256.,
                            "{phase}: smeared warp"
                        );
                    }
                }
            }
            let elapsed = start.elapsed();
            if done(self, elapsed) {
                eprintln!("{phase}: {} ms", elapsed.as_millis());
                return;
            }
            assert!(elapsed < Duration::from_secs(6), "timeout: {phase}");
        }
    }

    async fn measure(&mut self, moving: bool) {
        for link in &mut self.links {
            link.flow = Default::default();
        }
        let start = Instant::now();
        let mut ages = [vec![], vec![]];
        let mut last_tick = [0; 2];
        let mut advances = [0; 2];
        self.until(if moving { "moving" } else { "menu idle" }, |s, t| {
            if moving {
                for i in 0..2 {
                    if let Some(g) = s.ghost(i) {
                        if g.pose.tick > last_tick[i] {
                            advances[i] += 1;
                            last_tick[i] = g.pose.tick;
                        }
                        ages[i].push(s.start.elapsed().as_secs_f32() * 1000. - g.pose.feet[0]);
                    }
                }
            }
            t >= Duration::from_millis(2500)
        })
        .await;
        let seconds = start.elapsed().as_secs_f32();
        for (i, link) in self.links.iter().enumerate() {
            let name = self.riders[i].name().unwrap();
            for (dir, f) in ["up", "down"].into_iter().zip(&link.flow) {
                eprintln!(
                    "  {name} {dir}: {} UDP packets, {} dropped, {} bytes, {:.0} B/s",
                    f.packets,
                    f.drops,
                    f.bytes,
                    f.bytes as f32 / seconds
                );
                if moving {
                    assert!(f.drops > 0, "loss not exercised: {name} {dir}");
                }
            }
            if moving {
                assert!(advances[i] >= 10, "{name}: stalled playback");
                let a = &mut ages[i];
                a.sort_unstable_by(f32::total_cmp);
                eprintln!(
                    "  {name} rendered pose age p50/p95: {:.0}/{:.0} ms ({} distinct source ticks)",
                    a[a.len() / 2],
                    a[a.len() * 95 / 100],
                    advances[i]
                );
            }
        }
    }
}

fn activity(epoch: u32, map: &str, build: u8) -> Activity {
    Activity {
        epoch,
        map: map.into(),
        build: [build; 32],
        ..Activity::default()
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "opt in with rooms/tools/quality.sh (disposable invitations and network namespace)"]
async fn directory_link_quality() {
    let dir = PathBuf::from(std::env::var_os("SURF_QUALITY_KEYS").unwrap());
    let relay = Arc::new(
        Relay::bind(&dir.join("relay"), "127.0.0.1:0".parse().unwrap(), REV)
            .unwrap()
            .directory(),
    );
    let addr = relay.address().unwrap();
    let server = relay.clone();
    let job = tokio::spawn(async move { server.serve().await });
    eprintln!("one-way to relay: near 20±8 ms, far 110±30 ms; drop every 23rd UDP per direction");
    let links = [Link::new(addr, 20, 8), Link::new(addr, 110, 30)];
    let join = |i: usize, name: &str| {
        let path = dir.join("players").join(name);
        std::fs::write(
            path.join("address"),
            links[i].socket.local_addr().unwrap().to_string(),
        )
        .unwrap();
        Client::connect_directory(&path, REV, Scope::Local).unwrap()
    };
    let mut s = Session {
        riders: [join(0, "near"), join(1, "far")],
        links,
        start: Instant::now(),
        cut: 0,
    };
    s.until("join", |s, _| {
        s.riders
            .iter()
            .all(|c| c.status() == Status::Online && c.members().len() == 1)
    })
    .await;
    s.until("settle", |_, t| t >= Duration::from_millis(600))
        .await;
    s.measure(false).await;
    for c in &mut s.riders {
        assert!(c.publish(activity(1, "surf_a", 1)));
    }
    let visible = |s: &Session, _: Duration| (0..2).all(|i| s.ghost(i).is_some());
    s.until("first mutual pose", visible).await;
    assert!(s.riders[1].say("quality ping"));
    s.until("far to near chat", |s, _| {
        s.riders[0].lines().any(|l| l.ends_with(": quality ping"))
    })
    .await;
    s.measure(true).await;

    s.cut = 1;
    s.until("warp", |s, _| {
        (0..2).all(|i| s.ghost(i).is_some_and(|g| g.pose.cut == 1))
    })
    .await;
    // Keep both game threads publishing through a fixed bidirectional outage.
    s.links[1].block = [true; 2];
    let mut hidden = None;
    s.until("far link blackout", |s, t| {
        assert!(s.riders.iter().all(|c| c.peers().count() == 1));
        if (0..2).all(|i| s.ghost(i).is_none()) {
            hidden.get_or_insert(t);
        } else {
            assert!(hidden.is_none(), "stale ghost reappeared during blackout");
        }
        t >= Duration::from_millis(1200)
    })
    .await;
    eprintln!(
        "stale hidden: {} ms",
        hidden.expect("stale ghost").as_millis()
    );
    s.cut = 2;
    s.links[1].block = [false; 2];
    s.until("recovered", |s, _| {
        (0..2).all(|i| s.ghost(i).is_some_and(|g| g.pose.cut == 2))
    })
    .await;

    for a in [activity(2, "surf_a", 2), activity(3, "surf_b", 1)] {
        assert!(s.riders[1].publish(a.clone()));
        assert_eq!(s.riders[1].peers().count(), 0);
        s.until("different build or map", |s, _| {
            s.riders[0].members()[0].activity() == &a
        })
        .await;
        s.until("remain apart", |_, t| t >= Duration::from_millis(350))
            .await;
    }
    assert!(s.riders[1].publish(activity(4, "surf_a", 1)));
    s.until("rejoined", visible).await;

    // A -> B -> A before the relay can see either switch. Continue delivering
    // old downlink packets: none may render under the new recipient epoch.
    s.links[1].block[UP] = true;
    let down = &s.links[1].flow[DOWN];
    let before = down.packets - down.drops;
    assert!(s.riders[1].publish(activity(5, "surf_b", 1)));
    assert!(s.riders[1].publish(activity(6, "surf_a", 1)));
    s.until("old downlink rejected", |s, t| {
        assert!(s.ghost(1).is_none());
        t >= Duration::from_millis(350)
    })
    .await;
    let down = &s.links[1].flow[DOWN];
    assert!(
        down.packets - down.drops > before,
        "no old downlink traffic"
    );
    s.links[1].block[UP] = false;
    s.until("round trip recovered", |s, t| {
        visible(s, t) && s.riders[0].members()[0].activity().epoch == 6
    })
    .await;
    relay.shutdown().await;
    job.await.unwrap();
    for c in s.riders {
        c.shutdown();
    }
}
