// SPDX-License-Identifier: GPL-2.0-or-later
#![cfg(feature = "relay")]
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use surf_rooms::{Client, Pose, Scope, Status, relay::Relay};
use tokio::time::{sleep, timeout};

const REV: &str = "0123456789abcdef";
async fn pump(clients: &mut [Client], condition: impl Fn(&[Client]) -> bool) {
    timeout(Duration::from_secs(6), async {
        loop {
            for (i, c) in clients.iter_mut().enumerate() {
                c.frame(
                    Instant::now(),
                    Some(Pose {
                        feet: [i as f32 * 50., 10., 24.],
                        ..Pose::default()
                    }),
                );
            }
            if condition(clients) {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "room state: {:?}",
            clients
                .iter()
                .map(|p| (p.name(), p.members().len(), p.status()))
                .collect::<Vec<_>>()
        )
    });
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "needs private addresses and disposable invitations from tools/test.sh"]
async fn private_lan_requires_explicit_scope_and_the_invited_server() {
    use std::{fs, net::UdpSocket};
    let base = std::env::var_os("SURF_TEST_LAN").unwrap();
    let dir = Path::new(&base);
    let server = dir.join("relay");
    let addr = "192.168.65.1:44033".parse().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let key = server.join("key.der");
        fs::set_permissions(&key, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(Relay::bind_in(&server, addr, REV, 2, Scope::Lan).is_err());
        fs::set_permissions(key, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(Relay::bind(&server, addr, REV).is_err());
    assert!(Relay::bind_in(&server, "0.0.0.0:0".parse().unwrap(), REV, 2, Scope::Lan).is_err());
    let ep = Relay::bind_in(&server, addr, REV, 2, Scope::Lan).unwrap();
    let relay = tokio::spawn(async move { ep.serve().await });
    let a = dir.join("players/Blue");
    let b = dir.join("players/Gold");
    let lan = |path| Client::connect_in(path, REV, Scope::Lan).unwrap();
    let rejected = |p: &[Client]| p[0].status() == Status::Offline && p[0].name().is_none();
    pump(&mut [Client::connect(&a, REV).unwrap()], rejected).await;
    let address = a.join("address");
    let good = fs::read(&address).unwrap();
    fs::write(&address, [b'0'; 65]).unwrap();
    pump(&mut [lan(&a)], rejected).await;
    #[cfg(unix)]
    {
        fs::remove_file(&address).unwrap();
        std::os::unix::fs::symlink("/dev/null", &address).unwrap();
        pump(&mut [lan(&a)], rejected).await;
        fs::remove_file(&address).unwrap();
    }
    fs::write(&address, good).unwrap();
    let other = std::env::var_os("SURF_TEST_KEYS").unwrap();
    let other = Path::new(&other).join("players/rider0");
    pump(&mut [lan(&other)], rejected).await;
    fs::copy(other.join("server.der"), a.join("server.der")).unwrap();
    pump(&mut [lan(&a)], rejected).await;
    fs::copy(server.join("server.der"), a.join("server.der")).unwrap();
    let mut players = [lan(&a), lan(&b)];
    pump(&mut players, |ps| {
        ps.iter()
            .all(|p| p.members().len() == 1 && p.members()[0].ghost(Instant::now()).is_some())
    })
    .await;
    assert!(players[0].say("blue to gold"));
    assert!(players[1].say("gold to blue"));
    pump(&mut players, |ps| {
        ps[0].lines().any(|s| s == "Gold: gold to blue")
            && ps[1].lines().any(|s| s == "Blue: blue to gold")
    })
    .await;
    // No datagrams come back from this socket. The handshake must time out
    // without stalling a separate room participant or changing its status.
    let sink = UdpSocket::bind("192.168.65.1:0").unwrap();
    fs::write(a.join("address"), sink.local_addr().unwrap().to_string()).unwrap();
    let cancelled = lan(&a);
    sleep(Duration::from_millis(75)).await;
    let done = cancelled.disconnect();
    let before = Instant::now();
    while !done.is_finished() {
        assert!(before.elapsed() < Duration::from_secs(2));
        sleep(Duration::from_millis(5)).await;
    }
    let mut blocked = [lan(&a)];
    pump(&mut blocked, rejected).await;
    assert!(blocked[0].problem().unwrap().contains("UDP"));
    assert!(players[0].say("still here"));
    pump(&mut players, |ps| {
        ps[1].lines().any(|s| s == "Blue: still here")
    })
    .await;
    relay.abort();
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "needs isolated loopback and test invitation directory from tools/invitations.py"]
async fn invited_room() {
    let base = std::env::var_os("SURF_TEST_KEYS").unwrap();
    let dir = Path::new(&base);
    let ep =
        Arc::new(Relay::bind(&dir.join("relay"), "127.0.0.1:0".parse().unwrap(), REV).unwrap());
    let server = ep.clone();
    let task = tokio::spawn(async move {
        server.serve().await;
    });
    let join = |i, revision| {
        let path = dir.join(format!("players/rider{i}"));
        std::fs::write(path.join("address"), ep.address().unwrap().to_string()).unwrap();
        Client::connect(&path, revision).unwrap()
    };
    std::fs::write(dir.join("players/rider9/ticket"), [0u8; 32]).unwrap();
    // Bad revisions and unrecognised tickets fail before admission.
    for mut c in [join(0, "0000000000000000"), join(9, REV)] {
        pump(std::slice::from_mut(&mut c), |p| {
            p[0].status() == Status::Offline
        })
        .await;
        assert!(c.name().is_none());
    }
    let mut clients = vec![join(0, REV)];
    pump(&mut clients, |a| a[0].status() == Status::Online).await;
    // Check the single-use rule while seven other seats are still available.
    pump(&mut [join(0, REV)], |a| a[0].status() == Status::Offline).await;
    clients.extend((1..8).map(|i| join(i, REV)));
    pump(&mut clients, |a| {
        a.iter().all(|p| {
            p.members().len() == 7
                && p.members()
                    .iter()
                    .all(|m| m.ghost(Instant::now()).is_some())
        })
    })
    .await;
    for (i, c) in clients.iter().enumerate() {
        assert_eq!(c.name(), Some(format!("rider{i}").as_str()));
        for member in c.members() {
            let n: usize = member.name()[5..].parse().unwrap();
            assert_ne!(n, i);
            assert_eq!(
                member.ghost(Instant::now()).unwrap().pose.feet[0],
                n as f32 * 50.
            );
        }
    }
    pump(&mut [join(8, REV)], |a| a[0].status() == Status::Offline).await;
    // Stop pumping one game thread while the network thread stays online.
    // More than 32 ordered messages must backpressure, not evict the player.
    for _ in 0..5 {
        for c in &clients[1..] {
            assert!(c.say("burst"));
        }
        sleep(Duration::from_millis(550)).await;
    }
    pump(&mut clients, |a| {
        a.iter()
            .all(|c| c.status() == Status::Online && c.lines().any(|s| s.ends_with(": burst")))
    })
    .await;
    // Restore the server's three-message burst before testing moderation.
    sleep(Duration::from_secs(3)).await;
    assert!(clients[0].mute("rider1", true));
    let mut keep = Vec::new();
    clients[0].swap_mutes(&mut keep);
    let old = clients.remove(0);
    old.shutdown();
    pump(&mut clients, |p| p[0].members().len() == 6).await;
    let mut reconnected = join(0, REV);
    reconnected.swap_mutes(&mut keep);
    clients.insert(0, reconnected);
    pump(&mut clients, |p| p.iter().all(|c| c.members().len() == 7)).await;
    assert!(clients[1].say("hey; quit"));
    pump(&mut clients, |a| {
        a[7].lines().any(|s| s == "rider1: hey; quit")
    })
    .await;
    // A second sender's echo, ordered after the hidden line at the relay,
    // proves the muted reader has actually consumed that stream position.
    assert!(clients[7].say("sentinel"));
    pump(&mut clients, |a| {
        a[0].lines().any(|s| s == "rider7: sentinel")
    })
    .await;
    assert!(clients[0].lines().all(|s| !s.contains("hey")));
    assert!(clients[0].mute("rider1", false));
    ep.command("mute rider1");
    assert!(clients[1].say("muted line"));
    pump(&mut clients, |a| a[1].lines().any(|s| s == "Chat paused")).await;
    ep.command("unmute rider1");
    assert!(clients[1].say("back"));
    pump(&mut clients, |a| a[0].lines().any(|s| s == "rider1: back")).await;
    assert!(clients[0].lines().all(|s| !s.contains("muted line")));
    ep.command("kick rider7");
    pump(&mut clients, |a| {
        a[7].status() == Status::Offline && a[0].members().len() == 6
    })
    .await;
    assert!(clients.pop().unwrap().members().is_empty());
    clients.push(join(8, REV));
    pump(&mut clients, |a| {
        a[0].members()
            .iter()
            .any(|m| m.name() == "rider8" && m.ghost(Instant::now()).is_some())
    })
    .await;
    ep.command("ban rider8");
    pump(&mut clients, |a| {
        a[7].status() == Status::Offline && a[0].members().len() == 6
    })
    .await;
    clients[7] = join(8, REV);
    pump(&mut clients, |a| a[7].status() == Status::Offline).await;
    clients.pop();
    clients.pop().unwrap().shutdown();
    pump(&mut clients, |a| a[0].members().len() == 5).await;
    task.abort();
    drop(ep);
    drop(clients);
    std::fs::copy(
        dir.join("relay/members/rider9"),
        dir.join("players/rider9/ticket"),
    )
    .unwrap();
    let big = Arc::new(
        Relay::with_capacity(&dir.join("relay"), "127.0.0.1:0".parse().unwrap(), REV, 32).unwrap(),
    );
    let server = big.clone();
    let task = tokio::spawn(async move {
        server.serve().await;
    });
    let mut players: Vec<_> = (0..32)
        .map(|i| {
            let path = dir.join(format!("players/rider{i}"));
            std::fs::write(path.join("address"), big.address().unwrap().to_string()).unwrap();
            Client::connect(&path, REV).unwrap()
        })
        .collect();
    pump(&mut players, |a| {
        a.iter().all(|p| {
            p.members().len() == 31
                && p.members()
                    .iter()
                    .all(|m| m.ghost(Instant::now()).is_some())
        })
    })
    .await;
    assert!(players[31].say("room of 32"));
    pump(&mut players, |a| {
        a.iter()
            .all(|p| p.lines().any(|s| s == "rider31: room of 32"))
    })
    .await;
    task.abort();
}
