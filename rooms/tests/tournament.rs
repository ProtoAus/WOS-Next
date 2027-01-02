// SPDX-License-Identifier: GPL-2.0-or-later
#![cfg(feature = "relay")]
//! Uses the same isolated loopback and disposable rider invitations as loopback.rs.
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use surf_rooms::{
    Activity, Client, Pose, Scope, Status,
    cup::{Action, BATCH, Map, Match, Phase, Presence, Rider},
    relay::Relay,
};
use tokio::{
    net::UdpSocket,
    task::JoinHandle,
    time::{sleep, timeout},
};

const TICK: Duration = Duration::from_millis(15);

/// One player's own cable to the relay. Cutting it loses packets both ways,
/// so neither side is told, exactly like a crash or a dead link.
struct Wire {
    cut: Arc<AtomicBool>,
    addr: SocketAddr,
    job: JoinHandle<()>,
}
impl Wire {
    async fn new(relay: SocketAddr) -> Self {
        let near = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let far = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        far.connect(relay).await.unwrap();
        let addr = near.local_addr().unwrap();
        let cut = Arc::new(AtomicBool::new(false));
        let off = cut.clone();
        let job = tokio::spawn(async move {
            let (mut a, mut b) = ([0; 2048], [0; 2048]);
            let mut player = None;
            loop {
                tokio::select! {
                    Ok((n, from)) = near.recv_from(&mut a) => {
                        player = Some(from);
                        if !off.load(Ordering::Relaxed) {
                            let _ = far.send(&a[..n]).await;
                        }
                    }
                    Ok(n) = far.recv(&mut b) => {
                        if let Some(to) = player && !off.load(Ordering::Relaxed) {
                            let _ = near.send_to(&b[..n], to).await;
                        }
                    }
                }
            }
        });
        Self { cut, addr, job }
    }
}
impl Drop for Wire {
    fn drop(&mut self) {
        self.job.abort();
    }
}

async fn wait(p: &mut [Client], ok: impl Fn(&[Client]) -> bool) {
    timeout(Duration::from_secs(15), async {
        loop {
            for (i, c) in p.iter_mut().enumerate() {
                let pose = (i != 2).then_some(Pose {
                    feet: [i as f32 * 9000., 0., 20.],
                    ..Default::default()
                });
                c.frame(Instant::now(), pose);
            }
            if ok(p) {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "cup state: {:?}",
            p.iter().map(|c| (c.status(), c.cup())).collect::<Vec<_>>()
        )
    });
}
fn send(c: &Client, action: Action) {
    assert!(c.cup_send(c.cup().unwrap().command(action)));
}
fn all(ps: &[Client], phase: Phase) -> bool {
    ps.iter().all(|p| {
        p.cup()
            .and_then(|s| s.room.as_ref())
            .is_some_and(|m| m.phase == phase)
    })
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires the isolated loopback fixture used by rooms/tools/test.sh"]
async fn host_racer_and_late_watcher_share_a_cup() {
    exercise(None).await;
}

// Private fixture: four surf_fixture_N maps with an identical 135 ms straight
// course. The checker MUST calculate the result, not trust a time from us.
#[tokio::test(flavor = "current_thread")]
#[ignore = "needs disposable invitations, WOS_CUP_CHECKER and the synthetic WOS_CUP_MAPS fixture"]
async fn live_judge_refuses_time_claims_and_simulates_inputs() {
    let checker = std::env::var_os("WOS_CUP_CHECKER").unwrap();
    let maps = std::env::var_os("WOS_CUP_MAPS").unwrap();
    exercise(Some((Path::new(&checker), Path::new(&maps)))).await;
}
/// Everything up to GO: a host, a racer and a late watcher.
struct Cup {
    ep: Arc<Relay>,
    job: JoinHandle<()>,
    ps: [Client; 3],
    wires: [Wire; 3],
    dir: PathBuf,
    rev: String,
    activity: Activity,
    id: u32,
    other: u32,
}
async fn race(verified: Option<(&Path, &Path)>) -> Cup {
    let rev = if let Some((exe, _)) = verified {
        let output = std::process::Command::new(exe)
            .arg("--local-job-info")
            .output()
            .unwrap();
        String::from_utf8(output.stdout)
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_owned()
    } else {
        "0123456789abcdef".to_owned()
    };
    let root = std::env::var_os("SURF_TEST_KEYS").unwrap();
    let dir = Path::new(&root);
    let ep = Relay::bind(&dir.join("relay"), "127.0.0.1:0".parse().unwrap(), &rev)
        .unwrap()
        .directory();
    let ep = Arc::new(if let Some((exe, maps)) = verified {
        ep.verify_cups(exe, maps).unwrap()
    } else {
        ep
    });
    let relay = ep.clone();
    let job = tokio::spawn(async move { relay.serve().await });
    let relay = ep.address().unwrap();
    let wires = [
        Wire::new(relay).await,
        Wire::new(relay).await,
        Wire::new(relay).await,
    ];
    let mut ps = [0, 1, 2].map(|i| connect(dir, i, &wires[i], &rev));
    wait(&mut ps, |ps| ps.iter().all(|p| p.cup().is_some())).await;
    send(&ps[0], Action::Create);
    wait(&mut ps, |ps| {
        ps.iter().all(|c| c.cup().unwrap().list.len() == 1)
    })
    .await;
    let id = ps[2].cup().unwrap().list[0].id;
    send(&ps[1], Action::Watch(id));
    wait(&mut ps, |ps| {
        ps[0].cup().unwrap().room.as_ref().unwrap().riders.len() == 2
    })
    .await;
    let other = ps[1].cup().unwrap().me;
    send(&ps[0], Action::Seat(other, true));
    send(
        &ps[0],
        Action::Configure {
            seconds: 420,
            tiers: 5,
            pool: (0..4)
                .map(|i| Map {
                    id: format!("surf_fixture_{i}"),
                    tier: if i % 2 == 0 { 1 } else { 3 },
                })
                .collect(),
        },
    );
    send(&ps[0], Action::Begin);
    for turn in 0..4 {
        wait(&mut ps, |ps| {
            all(&ps[..2], Phase::Veto)
                && ps[..2]
                    .iter()
                    .all(|c| c.cup().unwrap().room.as_ref().unwrap().decisions.len() == turn)
        })
        .await;
        let next = ps[0].cup().unwrap().room.as_ref().unwrap().turn().unwrap();
        let index = usize::from(next == other);
        send(
            &ps[index],
            Action::Choose {
                turn: turn as u8,
                index: turn as u8,
            },
        );
    }
    wait(&mut ps, |ps| all(&ps[..2], Phase::Locked)).await;
    send(&ps[0], Action::Launch);
    wait(&mut ps, |ps| all(&ps[..2], Phase::Loading)).await;
    let map = ps[0]
        .cup()
        .unwrap()
        .room
        .as_ref()
        .unwrap()
        .current()
        .unwrap()
        .id
        .clone();
    assert!(
        ps.iter()
            .all(|p| p.cup().unwrap().verified == verified.is_some())
    );
    let build = if verified.is_some() {
        wait(&mut ps, |ps| {
            ps[0].cup().unwrap().room.as_ref().unwrap().build.is_some()
        })
        .await;
        ps[0].cup().unwrap().room.as_ref().unwrap().build.unwrap()
    } else {
        [3; 32]
    };
    for (i, c) in ps.iter_mut().enumerate() {
        assert!(c.publish(Activity {
            map: map.clone(),
            epoch: 1 + i as u32,
            build,
            route: (i != 2).then_some((0, 0)),
            ..Default::default()
        }));
        assert!(!c.map_acknowledged());
    }
    wait(&mut ps, |ps| ps.iter().all(Client::map_acknowledged)).await;
    for c in &ps[..2] {
        send(c, Action::Loaded);
    }
    wait(&mut ps, |ps| all(&ps[..2], Phase::Warmup)).await;
    send(&ps[2], Action::Watch(id));
    wait(&mut ps, |ps| {
        all(ps, Phase::Warmup)
            && ps[2]
                .peers()
                .filter(|p| p.follow(Instant::now()).is_some())
                .count()
                == 2
    })
    .await;
    send(&ps[2], Action::Ready);
    wait(&mut ps, |ps| !ps[2].cup().unwrap().error.is_empty()).await;
    for c in &ps[..2] {
        send(c, Action::Ready);
    }
    wait(&mut ps, |ps| all(ps, Phase::Countdown)).await;
    wait(&mut ps, |ps| all(ps, Phase::Race)).await;
    let activity = ps[0].activity().clone();
    Cup {
        ep,
        job,
        ps,
        wires,
        dir: dir.to_owned(),
        rev,
        activity,
        id,
        other,
    }
}
fn connect(dir: &Path, i: usize, wire: &Wire, rev: &str) -> Client {
    let path = dir.join(format!("players/rider{i}"));
    std::fs::write(path.join("address"), wire.addr.to_string()).unwrap();
    Client::connect_directory(&path, rev, Scope::Local).unwrap()
}
async fn exercise(verified: Option<(&Path, &Path)>) {
    let Cup {
        ep,
        job,
        mut ps,
        other,
        wires: _wires,
        ..
    } = race(verified).await;
    send(&ps[1], Action::Start(1));
    send(
        &ps[1],
        Action::Finish {
            attempt: 1,
            elapsed: 15_000,
        },
    );
    let expected = if verified.is_some() {
        wait(&mut ps, |ps| {
            ps[1].cup().unwrap().error.contains("Server simulation")
        })
        .await;
        assert_eq!(
            ps[1]
                .cup()
                .unwrap()
                .room
                .as_ref()
                .unwrap()
                .rider(other)
                .unwrap()
                .best,
            0
        );
        let mut frame = [0; 24];
        frame[..4].copy_from_slice(&450f32.to_le_bytes());
        for i in 0..16 {
            sleep(Duration::from_millis(60)).await;
            let mut data = vec![frame; 4];
            data[0][21] = if i == 0 { 2 } else { 0 };
            send(&ps[1], Action::Inputs { first: i * 4, data });
            for c in &mut ps {
                c.frame(Instant::now(), None);
            }
        }
        135_000
    } else {
        15_000
    };
    wait(&mut ps, |ps| {
        ps.iter().all(|p| {
            p.cup()
                .unwrap()
                .room
                .as_ref()
                .unwrap()
                .rider(other)
                .unwrap()
                .best
                == expected
        })
    })
    .await;
    send(&ps[2], Action::Leave);
    wait(&mut ps, |ps| ps[2].cup().unwrap().room.is_none()).await;
    ep.shutdown().await;
    job.await.unwrap();
}

impl Cup {
    /// The room as somebody with a working connection sees it.
    fn room(&self, viewer: usize) -> &Match {
        self.ps[viewer].cup().unwrap().room.as_ref().unwrap()
    }
    fn racer(&self, i: usize, viewer: usize) -> &Rider {
        let name = format!("rider{i}");
        let mut all = self.room(viewer).riders.iter();
        all.find(|r| r.name == name).unwrap()
    }
    fn cut(&self, i: usize, off: bool) {
        self.wires[i].cut.store(off, Ordering::Relaxed);
    }
    /// What the desktop does: try again for as long as it says it may.
    async fn back(&mut self, i: usize, epoch: u32) -> Duration {
        let start = Instant::now();
        let mut due = start;
        loop {
            for c in &mut self.ps {
                c.frame(Instant::now(), None);
            }
            let c = &self.ps[i];
            if c.cup().is_some_and(|s| s.room.is_some()) {
                break;
            }
            if c.status() == Status::Offline && Instant::now() >= due {
                assert!(c.retryable(), "{:?}", c.problem());
                self.ps[i] = connect(&self.dir, i, &self.wires[i], &self.rev);
                due = Instant::now() + Duration::from_secs(1);
            }
            assert!(start.elapsed() < Duration::from_secs(20));
            sleep(Duration::from_millis(10)).await;
        }
        let took = start.elapsed();
        let activity = Activity {
            epoch,
            ..self.activity.clone()
        };
        assert!(self.ps[i].publish(activity));
        wait(&mut self.ps, |ps| ps[i].map_acknowledged()).await;
        send(&self.ps[i], Action::Loaded);
        wait(&mut self.ps, |ps| {
            let s = ps[i].cup().unwrap();
            s.room.as_ref().unwrap().rider(s.me).unwrap().loaded
        })
        .await;
        took
    }
    async fn end(self) {
        self.ep.shutdown().await;
        self.job.await.unwrap();
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires the isolated loopback fixture used by rooms/tools/test.sh"]
async fn crashes_and_dead_links_give_every_place_back() {
    let mut c = race(None).await;
    let (room, order) = (c.id, c.room(2).order.clone());
    send(&c.ps[1], Action::Start(1));
    send(
        &c.ps[1],
        Action::Finish {
            attempt: 1,
            elapsed: 20_000,
        },
    );
    wait(&mut c.ps, |ps| {
        let m = ps[2].cup().unwrap().room.as_ref().unwrap();
        m.riders.iter().any(|r| r.best == 20_000)
    })
    .await;
    // The racer's game dies and is started again at once. The relay still has
    // the old session, and hears nothing from it.
    c.cut(1, true);
    let relay = c.ep.address().unwrap();
    let dead = std::mem::replace(&mut c.wires[1], Wire::new(relay).await);
    c.ps[1] = connect(&c.dir, 1, &c.wires[1], &c.rev);
    let took = c.back(1, 1).await;
    println!("crash and immediate restart: back after {took:?}");
    drop(dead);
    let r = c.racer(1, 2);
    assert_eq!((r.best, r.presence, r.out), (20_000, Presence::Here, false));
    assert_ne!(r.id, c.other);
    // The host's link dies for long enough that both sides notice.
    c.cut(0, true);
    wait(&mut c.ps, |ps| {
        let m = ps[2].cup().unwrap().room.as_ref().unwrap();
        ps[0].status() == Status::Offline && m.riders.iter().any(|r| r.presence == Presence::Away)
    })
    .await;
    assert_eq!(c.room(2).phase, Phase::Race);
    assert_eq!(c.racer(0, 2).presence, Presence::Away);
    c.cut(0, false);
    let took = c.back(0, 1).await;
    println!("dead link: back {took:?} after it works again");
    let m = c.room(0);
    assert_eq!((m.id, m.phase, m.round), (room, Phase::Race, 0));
    assert_eq!(m.host, c.ps[0].cup().unwrap().me);
    assert_eq!((m.order.len(), m.riders.len()), (order.len(), 3));
    // Leave is a choice, and can be taken back while the round runs.
    send(&c.ps[1], Action::Leave);
    wait(&mut c.ps, |ps| {
        let s = ps[1].cup().unwrap();
        s.room.is_none() && s.list.iter().any(|l| l.id == room && l.seat)
    })
    .await;
    assert_eq!(c.racer(1, 2).presence, Presence::Left);
    send(&c.ps[1], Action::Watch(room));
    wait(&mut c.ps, |ps| ps[1].cup().unwrap().room.is_some()).await;
    let r = c.racer(1, 2);
    assert_eq!(
        (r.seated, r.best, r.presence),
        (true, 20_000, Presence::Here)
    );
    c.end().await;
}

/// A desktop's run: keeps every input until the relay confirms it.
struct Run {
    i: usize,
    go: Instant,
    next: u32,
    kept: Vec<(u32, [u8; 24])>,
    sent: usize,
    me: u32,
}
impl Run {
    fn new(c: &Cup, i: usize) -> Self {
        let m = c.room(i);
        let gone = u32::from(m.seconds) * 1000 - m.remaining_ms;
        let go = Instant::now() - Duration::from_millis(gone.into());
        Self {
            i,
            go,
            next: (go.elapsed().as_millis() / 15) as u32,
            kept: vec![],
            sent: 0,
            me: c.ps[i].cup().unwrap().me,
        }
    }
    fn flush(&mut self, c: &mut Cup) {
        for p in &mut c.ps {
            p.frame(Instant::now(), None);
        }
        let Some(s) = c.ps[self.i].cup() else { return };
        let before = self.kept.len();
        self.kept.retain(|(slot, _)| *slot >= s.resume);
        self.sent = self.sent.saturating_sub(before - self.kept.len());
        if s.me != self.me {
            (self.me, self.sent) = (s.me, 0);
        }
        while self.sent < self.kept.len() {
            let part = &self.kept[self.sent..];
            let part = &part[..part.len().min(BATCH)];
            let action = Action::Inputs {
                first: part[0].0,
                data: part.iter().map(|f| f.1).collect(),
            };
            if !c.ps[self.i].cup_send(s.command(action)) {
                return;
            }
            self.sent += part.len();
        }
    }
    async fn play(&mut self, c: &mut Cup, ticks: u32, restart: bool) {
        for n in 0..ticks {
            let mut frame = [0; 24];
            frame[..4].copy_from_slice(&450f32.to_le_bytes());
            frame[21] = if restart && n == 0 { 2 } else { 0 };
            self.kept.push((self.next, frame));
            self.next += 1;
            if n % 4 == 3 {
                tokio::time::sleep_until((self.go + TICK * self.next).into()).await;
                self.flush(c);
            }
        }
    }
    async fn counted(&mut self, c: &mut Cup) {
        let start = Instant::now();
        while c.racer(self.i, 2).best != 135_000 {
            let error = c.ps[self.i].cup().map(|s| s.error.clone());
            assert!(start.elapsed() < Duration::from_secs(5), "{error:?}");
            sleep(Duration::from_millis(10)).await;
            self.flush(c);
        }
        assert_eq!(c.ps[self.i].cup().unwrap().error, "");
    }
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "needs disposable invitations, WOS_CUP_CHECKER and the synthetic WOS_CUP_MAPS fixture"]
async fn a_judged_run_survives_stalls_and_lost_connections() {
    let checker = std::env::var_os("WOS_CUP_CHECKER").unwrap();
    let maps = std::env::var_os("WOS_CUP_MAPS").unwrap();
    let mut c = race(Some((Path::new(&checker), Path::new(&maps)))).await;
    // Nothing gets through for three seconds in the middle of a run.
    let mut run = Run::new(&c, 1);
    run.play(&mut c, 32, true).await;
    assert_eq!(c.racer(1, 2).best, 0);
    c.cut(1, true);
    run.play(&mut c, 200, false).await;
    assert_eq!(c.racer(1, 2).best, 0);
    c.cut(1, false);
    run.counted(&mut c).await;
    // The connection itself is lost, and the run ends before the next one.
    let mut run = Run::new(&c, 0);
    run.play(&mut c, 32, true).await;
    c.cut(0, true);
    run.play(&mut c, 600, false).await;
    wait(&mut c.ps, |ps| ps[0].status() == Status::Offline).await;
    assert_eq!(c.racer(0, 2).best, 0);
    c.cut(0, false);
    c.back(0, 1).await;
    run.counted(&mut c).await;
    // A new game process has nothing to resend. It starts a run of its own.
    c.cut(1, true);
    let relay = c.ep.address().unwrap();
    let dead = std::mem::replace(&mut c.wires[1], Wire::new(relay).await);
    c.ps[1] = connect(&c.dir, 1, &c.wires[1], &c.rev);
    c.back(1, 1).await;
    drop(dead);
    let mut run = Run::new(&c, 1);
    run.play(&mut c, 60, true).await;
    let start = Instant::now();
    while c.racer(1, 2).attempt == 0 {
        assert!(start.elapsed() < Duration::from_secs(5));
        run.play(&mut c, 4, false).await;
    }
    assert_eq!(c.room(2).phase, Phase::Race);
    c.end().await;
}

/// Rankings travel on a stream of their own. They must arrive, survive a
/// restart of the relay, and never disturb anything when nobody offers them.
#[tokio::test(flavor = "current_thread")]
#[ignore = "requires the isolated loopback fixture used by rooms/tools/test.sh"]
async fn rankings_reach_players_and_a_relay_without_them_is_no_problem() {
    let rev = "0123456789abcdef";
    let root = std::env::var_os("SURF_TEST_KEYS").unwrap();
    let dir = Path::new(&root);
    let book = std::env::temp_dir().join(format!("cup-ranks-{}", std::process::id()));
    let gold = format!("g{}", "0".repeat(32));
    std::fs::write(
        &book,
        format!("cup 5 {gold} Gold-00000 1 nrider1 rider1 2\n"),
    )
    .unwrap();
    for ranked in [true, false, true] {
        let ep = Relay::bind(&dir.join("relay"), "127.0.0.1:0".parse().unwrap(), rev)
            .unwrap()
            .directory();
        if ranked {
            ep.rank_cups(&book).unwrap();
        }
        let ep = Arc::new(ep);
        let relay = ep.clone();
        let job = tokio::spawn(async move { relay.serve().await });
        let relay = ep.address().unwrap();
        let wires = [Wire::new(relay).await, Wire::new(relay).await];
        let mut ps = [0, 1].map(|i| connect(dir, i, &wires[i], rev));
        wait(&mut ps, |ps| ps.iter().all(|p| p.cup().is_some())).await;
        if ranked {
            wait(&mut ps, |ps| ps.iter().all(|p| p.standings().is_some())).await;
            let list = ps[1].standings().unwrap();
            assert_eq!((list.players, list.top.len()), (2, 2));
            assert_eq!(list.top[0].name, "Gold-00000");
            let me = list.me.as_ref().unwrap();
            assert_eq!((me.rank, me.name.as_str(), me.cups), (2, "rider1", 1));
            assert_eq!(ps[0].standings().unwrap().me.as_ref().unwrap().cups, 0);
        } else {
            sleep(Duration::from_millis(600)).await;
            wait(&mut ps, |_| true).await;
            assert!(ps.iter().all(|p| p.standings().is_none()));
        }
        assert!(ps.iter().all(|p| p.status() == Status::Online));
        send(&ps[0], Action::Create);
        wait(&mut ps, |ps| {
            ps.iter().all(|c| c.cup().unwrap().list.len() == 1)
        })
        .await;
        if ranked {
            wait(&mut ps, |ps| ps[0].standings().unwrap().racers.len() == 1).await;
        }
        for p in ps {
            p.disconnect();
        }
        ep.shutdown().await;
        job.abort();
    }
    std::fs::remove_file(book).unwrap();
}
