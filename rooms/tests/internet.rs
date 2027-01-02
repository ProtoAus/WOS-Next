// SPDX-License-Identifier: GPL-2.0-or-later
#![cfg(feature = "relay")]
use std::{
    fs,
    net::SocketAddr,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use surf_rooms::{Client, Scope, Status, relay::Relay};
use tokio::time::{sleep, timeout};

const REV: &str = "0123456789abcdef";

async fn rejected(mut client: Client) {
    timeout(Duration::from_secs(6), async {
        while client.status() == Status::Joining {
            client.frame(Instant::now(), None);
            sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(client.status(), Status::Offline);
        assert!(client.name().is_none());
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "unshare -Urn only: assign a synthetic public IP to lo, provision SURF_TEST_INTERNET with --internet IP Blue Gold and a separate SURF_TEST_KEYS"]
async fn internet_requires_directory_pin_and_separate_guest_consent() {
    let devices = fs::read_to_string("/proc/net/dev").unwrap();
    assert!(
        devices
            .lines()
            .skip(2)
            .all(|line| line.trim_start().starts_with("lo:"))
    );
    let root = PathBuf::from(std::env::var_os("SURF_TEST_INTERNET").unwrap());
    let other = PathBuf::from(std::env::var_os("SURF_TEST_KEYS").unwrap()).join("relay");
    let server = root.join("relay");
    let address = fs::read_to_string(server.join("address")).unwrap();
    let addr: SocketAddr = address.trim().parse().unwrap();
    let mut wrong = addr;
    wrong.set_port(0);
    assert!(Relay::bind_in(&server, wrong, REV, 2, Scope::Internet).is_err());
    assert!(Relay::bind_in(&other, addr, REV, 2, Scope::Internet).is_err());
    for scope in [Scope::Local, Scope::Lan] {
        assert!(Relay::bind_in(&server, addr, REV, 2, scope).is_err());
    }
    let ep = Relay::bind_in(&server, addr, REV, 32, Scope::Internet).unwrap();
    timeout(Duration::from_millis(100), ep.serve())
        .await
        .unwrap();
    let ep = Arc::new(ep.directory());
    let relay = ep.clone();
    let job = tokio::spawn(async move { relay.serve().await });
    let a = root.join("players/Blue");
    let b = root.join("players/Gold");
    let join = |path| Client::connect_directory(path, REV, Scope::Internet).unwrap();
    let public = root.join("public");
    assert!(!public.join("ticket").exists());
    rejected(join(&public)).await; // server must opt in independently
    rejected(Client::connect_in(&a, REV, Scope::Internet).unwrap()).await;
    for scope in [Scope::Local, Scope::Lan] {
        rejected(Client::connect_directory(&a, REV, scope).unwrap()).await;
    }
    fs::copy(other.join("server.der"), a.join("server.der")).unwrap();
    rejected(join(&a)).await;
    fs::copy(server.join("server.der"), a.join("server.der")).unwrap();
    fs::write(a.join("ticket"), [0; 32]).unwrap();
    rejected(join(&a)).await;
    fs::copy(server.join("members/Blue"), a.join("ticket")).unwrap();
    let mut players = [join(&a), join(&b)];
    timeout(Duration::from_secs(6), async {
        while players.iter().any(|p| p.members().len() != 1) {
            for p in &mut players {
                p.frame(Instant::now(), None);
                assert_ne!(p.status(), Status::Offline, "{:?}", p.problem());
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(players[0].name(), Some("Blue"));
    assert_eq!(players[1].name(), Some("Gold"));

    // Eight pending admissions, independently of the 30 remaining seats.
    let mut roots = quinn::rustls::RootCertStore::empty();
    roots
        .add(fs::read(server.join("server.der")).unwrap().into())
        .unwrap();
    let mut client = quinn::Endpoint::client(SocketAddr::new(addr.ip(), 0)).unwrap();
    client.set_default_client_config(
        quinn::ClientConfig::with_root_certificates(Arc::new(roots)).unwrap(),
    );
    let connect = || client.connect(addr, &addr.ip().to_string()).unwrap();
    timeout(Duration::from_secs(3), async {
        let mut pending = Vec::new();
        for _ in 0..8 {
            pending.push(connect().await.unwrap());
        }
        assert!(connect().await.is_err());
    })
    .await
    .unwrap();
    ep.shutdown().await;
    job.await.unwrap();
    drop(players);
    drop(ep);
    // The previous QUIC endpoint may still be draining its connections.
    let addr = SocketAddr::new(addr.ip(), 44034);
    for profile in [&server, &a, &public] {
        fs::write(profile.join("address"), addr.to_string()).unwrap();
    }
    let ep = Arc::new(
        Relay::bind_in(&server, addr, REV, 3, Scope::Internet)
            .unwrap()
            .directory()
            .allow_guests()
            .unwrap(),
    );
    let book = server.join("names-test");
    ep.rank_cups(&book).unwrap();
    let relay = ep.clone();
    let job = tokio::spawn(async move { relay.serve().await });
    let session = surf_rooms::GuestSession::default();
    let returning = || Client::resume_directory(&public, REV, Scope::Internet, &session).unwrap();
    let mut group = [returning(), join(&public), join(&a)];
    let ready = |group: &mut [Client; 3]| {
        for p in group.iter_mut() {
            p.frame(Instant::now(), None);
        }
        group.iter().all(|p| p.members().len() == 2)
    };
    timeout(Duration::from_secs(4), async {
        while !ready(&mut group) {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let guest = group[0].name().unwrap().to_owned();
    assert!(guest.starts_with("Guest"));
    assert_ne!(group[1].name(), Some(guest.as_str()));
    assert_eq!(group[2].name(), Some("Blue"));
    assert!(group[0].say("hello lobby"));
    timeout(Duration::from_secs(4), async {
        while !group
            .iter()
            .all(|p| p.history().any(|line| line.ends_with("hello lobby")))
        {
            ready(&mut group);
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let [client, second, named] = group;
    drop(client);
    // A new process that saved only the key is the same guest again.
    let session = surf_rooms::GuestSession::restored(session.secret().unwrap());
    let returning = || Client::resume_directory(&public, REV, Scope::Internet, &session).unwrap();
    let mut group = [returning(), second, named];
    timeout(Duration::from_secs(4), async {
        while !ready(&mut group) {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(group[0].name(), Some(guest.as_str()));
    // The name a guest chose is theirs in the lobby too, and moderation
    // still reaches them under it.
    session.race_as([7; 32], "Skye");
    drop(group);
    let mut group = [returning(), join(&public), join(&a)];
    let chosen = |group: &[Client; 3], stem: &str| {
        let seen = |p: &Client| {
            p.members()
                .iter()
                .find(|m| m.name().starts_with(stem))
                .map(|m| m.name().to_owned())
        };
        let name = seen(&group[1])?;
        (seen(&group[2])? == name && group[0].name()? == name).then_some(name)
    };
    timeout(Duration::from_secs(6), async {
        while !ready(&mut group) || chosen(&group, "Skye-").is_none() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(group[0].rename("Nova"));
    timeout(Duration::from_secs(6), async {
        while !ready(&mut group) || chosen(&group, "Nova-").is_none() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let guest = chosen(&group, "Nova-").unwrap();
    assert_eq!(group[1].members().len(), 2);
    ep.command(&format!("ban {guest}"));
    timeout(Duration::from_secs(4), async {
        while group[0].status() != Status::Offline {
            ready(&mut group);
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(!group[0].retryable());
    rejected(returning()).await;
    let _ = fs::remove_file(book);
    ep.shutdown().await;
    job.await.unwrap();
}
