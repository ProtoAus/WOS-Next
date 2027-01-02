// SPDX-License-Identifier: GPL-2.0-or-later
//! Exercise both real worker processes and the QUIC directory, not a pose mock.
//! See rooms/README.md for disposable invitations and local-only prerequisites.
#![cfg(feature = "relay")]
#[path = "../src/bin/room_relay/arenas.rs"]
mod arenas;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use surf_rooms::{
    Activity, Client, Scope,
    arena::{BUILD, Flight, Input, Kind, MAP, Mode, Phase},
    relay::Relay,
};

async fn until(clients: &mut [Client], mut done: impl FnMut(&[Client]) -> bool) {
    let start = Instant::now();
    loop {
        for c in clients.iter_mut() {
            c.frame(Instant::now(), None);
        }
        if done(clients) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out: {:?}",
            clients
                .iter()
                .map(|c| (
                    c.status(),
                    c.activity().map.as_str(),
                    c.arena_snapshot()
                        .map(|s| (s.phase, s.now_ms, s.riders.len()))
                ))
                .collect::<Vec<_>>()
        );
        tokio::time::sleep(Duration::from_millis(7)).await;
    }
}
#[tokio::test(flavor = "current_thread")]
#[ignore = "needs disposable SURF_TEST_KEYS, WOS_ARENA_CHECKER and WOS_ARENA_MAP"]
async fn two_courtyard_matches_and_ordinary_surf() {
    let root = PathBuf::from(std::env::var_os("SURF_TEST_KEYS").unwrap());
    let rev = "0123456789abcdef";
    let server = Relay::with_capacity(&root.join("relay"), "127.0.0.1:0".parse().unwrap(), rev, 8)
        .unwrap()
        .directory();
    let server = Arc::new(arenas::configure(server).unwrap());
    let relay = server.clone();
    let task = tokio::spawn(async move { relay.serve().await });
    let mut clients: Vec<_> = (0..5)
        .map(|n| {
            let dir = root.join(format!("players/rider{n}"));
            std::fs::write(dir.join("address"), server.address().unwrap().to_string()).unwrap();
            Client::connect_directory(&dir, rev, Scope::Local).unwrap()
        })
        .collect();
    until(&mut clients, |cs| {
        cs.iter()
            .all(|c| Mode::BOTH.into_iter().all(|m| c.arena_available(m)))
    })
    .await;
    let activity = |key: &str, epoch| Activity {
        map: key.into(),
        build: BUILD,
        epoch,
        ..Default::default()
    };
    for (i, c) in clients.iter_mut().enumerate() {
        let key = Mode::BOTH.get(i / 2).map_or(MAP, |m| m.key());
        assert!(c.publish(activity(key, 1)));
    }
    until(&mut clients, |cs| {
        cs[..4].iter().all(|c| {
            c.arena_snapshot()
                .is_some_and(|s| s.riders.len() == 2 && s.phase == Phase::Live)
        })
    })
    .await;
    assert_eq!(clients[0].arena_snapshot().unwrap().objects.len(), 115);
    assert!(clients[4].arena_snapshot().is_none());
    let bomb = clients[2].arena_snapshot().unwrap().objects[0];
    assert_eq!((bomb.kind, bomb.state), (Kind::Bomb, Flight::Held));
    let send = |c: &Client, seq, press| {
        let s = c.arena_snapshot().unwrap();
        let me = s.rider(c.arena_id()).unwrap();
        assert!(c.arena_send(Input {
            seq,
            press,
            round: s.round,
            seen_ms: s.now_ms,
            yaw: me.yaw,
            pitch: me.pitch,
            forward: 100.,
            ..Input::default()
        }));
    };
    let serving = clients
        .iter()
        .position(|c| c.arena_id() == bomb.target)
        .unwrap();
    send(&clients[serving], 1, 1);
    send(&clients[0], 1, 2);
    until(&mut clients, |cs| {
        cs[0]
            .arena_snapshot()
            .unwrap()
            .objects
            .iter()
            .any(|o| o.state == Flight::Toss)
            && cs[2]
                .arena_snapshot()
                .unwrap()
                .objects
                .iter()
                .any(|o| o.state == Flight::Flying)
    })
    .await;
    let toss = clients[0]
        .arena_snapshot()
        .unwrap()
        .rider(clients[0].arena_id())
        .unwrap()
        .toss_ms;
    until(&mut clients, |cs| {
        cs[0].arena_snapshot().unwrap().now_ms >= toss + 375
    })
    .await;
    send(&clients[0], 28, 1);
    until(&mut clients, |cs| {
        cs[1]
            .arena_snapshot()
            .unwrap()
            .objects
            .iter()
            .any(|o| o.owner == cs[0].arena_id() && o.state == Flight::Flying && o.hot)
    })
    .await;
    assert!(clients[0].publish(activity(Mode::Bomb.key(), 2)));
    until(&mut clients, |cs| {
        cs[0]
            .arena_snapshot()
            .is_some_and(|s| s.mode == Mode::Bomb && s.riders.len() == 3)
            && cs[1].arena_snapshot().is_some_and(|s| s.riders.len() == 1)
    })
    .await;
    assert!(clients[0].publish(activity(MAP, 3)));
    until(&mut clients, |cs| {
        cs[0].arena_snapshot().is_none()
            && cs[3].arena_snapshot().is_some_and(|s| s.riders.len() == 2)
    })
    .await;
    server.shutdown().await;
    task.await.unwrap();
}
