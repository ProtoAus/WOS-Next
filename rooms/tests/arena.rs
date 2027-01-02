// SPDX-License-Identifier: GPL-2.0-or-later
#![cfg(feature = "relay")]
//! Uses the disposable rider0..31 invitations from rooms/tools/test.sh.
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread::ThreadId,
    time::{Duration, Instant},
};
use surf_rooms::{
    Activity, Client, Pose, Scope, Status,
    arena::{
        BUILD, Driver, Flight, Input, LIMIT, MAP, Mode, Object, Rider, STEP_MS, Seat, Snapshot,
    },
    relay::Relay,
};
use tokio::{
    task::JoinHandle,
    time::{sleep, timeout},
};

#[derive(Default)]
struct Probe {
    thread: Option<ThreadId>,
    ticks: u32,
    ids: Vec<u32>,
    inputs: Vec<(u32, Input)>,
    fail: bool,
    objects: u32,
}
struct Fake(Mode, Arc<Mutex<Probe>>);
impl Driver for Fake {
    fn tick(&mut self, seats: &[Seat]) -> std::io::Result<Snapshot> {
        let mut p = self.1.lock().unwrap();
        if p.fail {
            return Err(std::io::Error::other("stopped"));
        }
        p.thread = Some(std::thread::current().id());
        p.ticks += 1;
        p.ids = seats.iter().map(|s| s.id).collect();
        for seat in seats {
            assert!(seat.inputs.len() <= 16);
            p.inputs.extend(seat.inputs.iter().map(|i| (seat.id, *i)));
        }
        Ok(Snapshot {
            mode: self.0,
            now_ms: p.ticks * STEP_MS,
            objects: (1..=p.objects)
                .map(|id| Object {
                    id,
                    state: Flight::Flying,
                    ..Default::default()
                })
                .collect(),
            riders: seats
                .iter()
                .map(|s| Rider {
                    id: s.id,
                    ack: p
                        .inputs
                        .iter()
                        .rev()
                        .find(|i| i.0 == s.id)
                        .map_or(0, |i| i.1.seq),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
    }
}

struct Fixture {
    relay: Arc<Relay>,
    task: JoinHandle<()>,
    clients: Vec<Client>,
    probes: [Arc<Mutex<Probe>>; 2],
}
impl Fixture {
    async fn start(riders: std::ops::Range<usize>, enabled: bool) -> Self {
        const REV: &str = "0123456789abcdef";
        let dir = PathBuf::from(std::env::var_os("SURF_TEST_KEYS").unwrap());
        let mut server =
            Relay::with_capacity(&dir.join("relay"), "127.0.0.1:0".parse().unwrap(), REV, 32)
                .unwrap()
                .directory();
        let probes: [Arc<Mutex<Probe>>; 2] = Default::default();
        if enabled {
            server = server.arenas(Mode::BOTH.map(|mode| {
                Box::new(Fake(mode, probes[mode as usize].clone())) as Box<dyn Driver>
            }));
        }
        let relay = Arc::new(server);
        let ep = relay.clone();
        let task = tokio::spawn(async move { ep.serve().await });
        let mut clients: Vec<_> = riders
            .map(|i| {
                let path = dir.join(format!("players/rider{i}"));
                std::fs::write(path.join("address"), relay.address().unwrap().to_string()).unwrap();
                Client::connect_directory(&path, REV, Scope::Local).unwrap()
            })
            .collect();
        wait(&mut clients, |ps| {
            ps.iter().all(|p| {
                p.cup().is_some()
                    && (!enabled || Mode::BOTH.into_iter().all(|m| p.arena_available(m)))
            })
        })
        .await;
        Self {
            relay,
            task,
            clients,
            probes,
        }
    }
    async fn stop(mut self) {
        self.relay.shutdown().await;
        self.task.await.unwrap();
        wait(&mut self.clients, |ps| {
            ps.iter().all(|p| p.status() == Status::Offline)
        })
        .await;
        assert!(
            self.clients
                .iter()
                .all(|p| p.arena_id() == 0 && p.arena_snapshot().is_none())
        );
    }
}

async fn wait(clients: &mut [Client], ok: impl Fn(&[Client]) -> bool) {
    timeout(Duration::from_secs(6), async {
        loop {
            for c in clients.iter_mut() {
                c.frame(Instant::now(), Some(Pose::default()));
            }
            if ok(clients) {
                return;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "directory: {:?}",
            clients
                .iter()
                .map(|c| (
                    c.status(),
                    c.activity().map.as_str(),
                    c.arena_snapshot().map(|s| s.riders.len())
                ))
                .collect::<Vec<_>>()
        )
    });
}
fn activity(map: &str, epoch: u32) -> Activity {
    Activity {
        map: map.into(),
        build: BUILD,
        epoch,
        ..Default::default()
    }
}
fn input(seq: u32, press: u8) -> Input {
    Input {
        seq,
        press,
        side: 450.,
        ..Default::default()
    }
}
fn seated(p: &Client, mode: Mode, ids: &[u32]) -> bool {
    p.arena_snapshot().is_some_and(|s| {
        s.mode == mode && s.riders.len() == ids.len() && ids.iter().all(|id| s.rider(*id).is_some())
    })
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires disposable invitations from rooms/tools/test.sh"]
async fn both_matches_share_the_cup_directory_but_not_poses_inputs_or_map_chat() {
    use Mode::*;
    let mut f = Fixture::start(0..4, true).await;
    // A full active-object snapshot spans multiple QUIC packets and exceeds
    // the social stream's original 8 KiB window.
    f.probes[0].lock().unwrap().objects = 512;
    let ps = &mut f.clients;
    let [a, b, c] = [0, 1, 2].map(|i| ps[i].arena_id());
    assert_eq!(a, ps[0].cup().unwrap().me);
    assert_ne!(a, 0);
    let mut wrong = activity(Battle.key(), 1);
    wrong.build[31] ^= 1;
    assert!(!ps[0].publish(wrong));
    for (p, map) in ps
        .iter_mut()
        .zip([Battle.key(), Battle.key(), Bomb.key(), MAP])
    {
        assert!(p.publish(activity(map, 1)));
    }
    assert!(!ps[3].arena_send(input(1, 1)));
    assert!(!ps[0].arena_send(Input::default()));
    assert!(ps[0].arena_send(input(1, 1)));
    assert!(ps[0].arena_send(input(2, 0)));
    assert!(ps[0].arena_send(input(3, 2)));
    wait(ps, |p| {
        seated(&p[0], Battle, &[a, b])
            && seated(&p[1], Battle, &[a, b])
            && seated(&p[2], Bomb, &[c])
            && p[1].arena_snapshot().unwrap().rider(a).unwrap().ack == 3
    })
    .await;
    assert!(ps[3].arena_snapshot().is_none());
    assert_eq!(
        ps[0].arena_snapshot().unwrap().objects.last().unwrap().id,
        512
    );
    assert!(ps[2].arena_snapshot().unwrap().objects.is_empty());
    let [battle, bomb] = &f.probes;
    {
        let first = battle.lock().unwrap();
        let second = bomb.lock().unwrap();
        assert_ne!(first.thread, Some(std::thread::current().id()));
        assert_ne!(first.thread, second.thread);
        assert!(first.inputs.contains(&(a, input(1, 1))));
        assert!(first.inputs.contains(&(a, input(3, 2))));
        assert!(second.inputs.is_empty());
    }
    assert!(ps[0].say_map("battle only"));
    wait(ps, |p| p[1].history().any(|l| l.ends_with("battle only"))).await;
    assert!(
        ps[2..]
            .iter()
            .all(|p| !p.history().any(|l| l.contains("battle only")))
    );
    assert!(ps.iter().all(|p| {
        p.members()
            .iter()
            .all(|m| m.ghost(Instant::now()).is_none())
    }));
    assert!(ps[0].publish(activity(Bomb.key(), 2)));
    assert!(ps[0].arena_snapshot().is_none());
    assert!(ps[0].arena_send(input(4, 1)));
    wait(ps, |p| {
        seated(&p[0], Bomb, &[a, c])
            && seated(&p[1], Battle, &[b])
            && seated(&p[2], Bomb, &[a, c])
            && p[2].arena_snapshot().unwrap().rider(a).unwrap().ack == 4
    })
    .await;
    assert_eq!(bomb.lock().unwrap().inputs, [(a, input(4, 1))]);
    assert!(!ps[0].history().any(|l| l.contains("battle only")));
    assert!(ps[0].publish(activity(Battle.key(), 3)));
    assert!(ps[0].publish(activity(Bomb.key(), 4)));
    assert!(ps[0].arena_snapshot().is_none());
    wait(ps, |p| seated(&p[0], Bomb, &[a, c])).await;
    for p in &mut ps[..3] {
        assert!(p.publish(activity(MAP, 5)));
    }
    wait(ps, |p| {
        p.iter().all(|c| {
            c.arena_snapshot().is_none()
                && c.peers()
                    .filter(|m| m.ghost(Instant::now()).is_some())
                    .count()
                    == 3
        })
    })
    .await;
    let ticks = f.probes.each_ref().map(|probe| {
        let p = probe.lock().unwrap();
        assert!(p.ids.is_empty());
        p.ticks
    });
    sleep(Duration::from_millis(80)).await;
    assert_eq!(ticks, f.probes.each_ref().map(|p| p.lock().unwrap().ticks));
    f.stop().await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires disposable invitations from rooms/tools/test.sh"]
async fn no_arena_grant_leaves_the_regular_directory_and_cup_usable() {
    let mut f = Fixture::start(4..6, false).await;
    let ps = &mut f.clients;
    assert!(!ps[0].arena_available(Mode::Bomb));
    assert!(!ps[0].publish(activity(Mode::Bomb.key(), 1)));
    assert!(ps[0].publish(activity(MAP, 1)));
    assert!(ps[0].say("still here"));
    wait(ps, |p| {
        p[0].map_acknowledged() && p[1].history().any(|l| l.contains("still here"))
    })
    .await;
    f.stop().await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires disposable invitations from rooms/tools/test.sh"]
async fn driver_error_disables_only_its_mode() {
    let mut f = Fixture::start(6..8, true).await;
    let ps = &mut f.clients;
    for (c, mode) in ps.iter_mut().zip(Mode::BOTH) {
        assert!(c.publish(activity(mode.key(), 1)));
    }
    wait(ps, |p| p.iter().all(|c| c.arena_snapshot().is_some())).await;
    f.probes[0].lock().unwrap().fail = true;
    wait(ps, |p| p.iter().all(|c| !c.arena_available(Mode::Battle))).await;
    assert!(ps[0].arena_snapshot().is_none());
    assert!(!ps[0].arena_send(input(1, 1)));
    assert!(ps[0].publish(activity(Mode::Bomb.key(), 2)));
    wait(ps, |p| {
        p.iter().all(|c| {
            c.cup().is_some() && seated(c, Mode::Bomb, &[p[0].arena_id(), p[1].arena_id()])
        })
    })
    .await;
    f.stop().await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires disposable invitations from rooms/tools/test.sh"]
async fn capacity_is_per_mode_and_a_departure_reopens_the_seat() {
    let mut f = Fixture::start(8..8 + LIMIT + 2, true).await;
    // Pause one game thread on an empty directory. Its client-side count
    // will still allow an attempt after the server has filled every seat.
    let mut stale = f.clients.pop().unwrap();
    let ps = &mut f.clients;
    for c in &mut ps[..LIMIT] {
        assert!(c.publish(activity(Mode::Battle.key(), 1)));
    }
    wait(ps, |p| {
        p[LIMIT]
            .members()
            .iter()
            .filter(|m| m.activity().map == Mode::Battle.key())
            .count()
            == LIMIT
            && p[0]
                .arena_snapshot()
                .is_some_and(|s| s.riders.len() == LIMIT)
    })
    .await;
    assert!(stale.publish(activity(Mode::Battle.key(), 1)));
    wait(std::slice::from_mut(&mut stale), |p| {
        p[0].status() == Status::Offline
    })
    .await;
    assert!(ps[LIMIT].arena_available(Mode::Battle));
    assert!(!ps[LIMIT].publish(activity(Mode::Battle.key(), 1)));
    assert!(ps[LIMIT].publish(activity(Mode::Bomb.key(), 1)));
    assert!(ps[0].arena_send(input(1, 1)));
    assert!(ps[0].publish(activity(MAP, 2)));
    wait(ps, |p| {
        p[LIMIT]
            .members()
            .iter()
            .any(|m| m.id() == p[0].arena_id() && m.activity().map == MAP)
    })
    .await;
    assert!(ps[LIMIT].publish(activity(Mode::Battle.key(), 2)));
    wait(ps, |p| {
        p[LIMIT]
            .arena_snapshot()
            .is_some_and(|s| s.riders.len() == LIMIT && s.rider(p[0].arena_id()).is_none())
    })
    .await;
    f.stop().await;
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires disposable invitations from rooms/tools/test.sh"]
async fn cup_only_client_keeps_its_offer_and_cannot_claim_an_arena() {
    // A WSR6 client that knows only the original player stream and the
    // server's WSC4 offer. Never open the second player stream.
    let mut f = Fixture::start(23..24, true).await;
    let path = PathBuf::from(std::env::var_os("SURF_TEST_KEYS").unwrap()).join("players/rider24");
    let mut roots = quinn::rustls::RootCertStore::empty();
    roots
        .add(std::fs::read(path.join("server.der")).unwrap().into())
        .unwrap();
    let mut endpoint = quinn::Endpoint::client("127.0.0.1:0".parse().unwrap()).unwrap();
    endpoint.set_default_client_config(
        quinn::ClientConfig::with_root_certificates(Arc::new(roots)).unwrap(),
    );
    timeout(Duration::from_secs(6), async {
        let conn = endpoint
            .connect(f.relay.address().unwrap(), "localhost")
            .unwrap()
            .await
            .unwrap();
        let (mut tx, _rx) = conn.open_bi().await.unwrap();
        tx.write_all(b"WSR6/private/map-browser!0123456789abcdef")
            .await
            .unwrap();
        tx.write_all(&std::fs::read(path.join("ticket")).unwrap())
            .await
            .unwrap();
        let (mut cup_tx, mut cup_rx) = conn.accept_bi().await.unwrap();
        let mut offer = [0; 4];
        cup_rx.read_exact(&mut offer).await.unwrap();
        assert_eq!(&offer, b"WSC4");
        cup_tx.write_all(&offer).await.unwrap();
        let mut length = [0; 2];
        cup_rx.read_exact(&mut length).await.unwrap();
        assert_ne!(u16::from_le_bytes(length), 0);
        tx.write_all(b"\x07\0\0\0\0\x05hello").await.unwrap();
        wait(&mut f.clients, |ps| {
            ps[0].history().any(|l| l.ends_with("rider24: hello"))
        })
        .await;
        let build: String = BUILD.iter().map(|b| format!("{b:02x}")).collect();
        let claim = format!("1 {} {build} 000000000000 0", Mode::Battle.key());
        tx.write_all(&[6, 0, 0, 0, 0, claim.len() as u8])
            .await
            .unwrap();
        tx.write_all(claim.as_bytes()).await.unwrap();
        conn.closed().await;
        wait(&mut f.clients, |ps| ps[0].members().is_empty()).await;
        assert_eq!(f.probes[0].lock().unwrap().ticks, 0);
    })
    .await
    .unwrap();
    f.stop().await;
}
