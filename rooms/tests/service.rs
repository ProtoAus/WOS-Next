// SPDX-License-Identifier: GPL-2.0-or-later
#![cfg(all(feature = "relay", target_os = "linux"))]
use std::{
    fs,
    io::Write,
    os::{
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixDatagram},
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use surf_rooms::{Client, Scope, Status};

struct Host(Child);
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_until(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(4),
            "service timed out"
        );
        sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "run via rooms/service/test.sh in an isolated network and mount namespace"]
fn service_ignores_stdin_and_closes_live_wsr6_clients_on_signal() {
    let devices = fs::read_to_string("/proc/net/dev").unwrap();
    assert!(
        devices
            .lines()
            .skip(2)
            .all(|l| l.trim_start().starts_with("lo:"))
    );
    let root = PathBuf::from(std::env::var_os("SURF_TEST_SERVICE").unwrap());
    let revision = std::env::var("WOS_REVISION").unwrap();
    let addr = std::env::var("WOS_BIND").unwrap();
    let name = format!("wos-relay-test-{}", std::process::id());
    let socket = SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    let notify = UnixDatagram::bind_addr(&socket).unwrap();
    notify
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();

    for guests in [false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_room-relay"));
        command.args(["--service", "--internet", "--directory"]);
        if guests {
            command.arg("--guests").stdin(Stdio::piped());
        } else {
            command.stdin(Stdio::null());
        }
        let mut host = Host(
            command
                .arg(root.join("relay"))
                .args([&addr, &revision, "32"])
                .env("NOTIFY_SOCKET", format!("@{name}"))
                .spawn()
                .unwrap(),
        );
        let mut buf = [0; 32];
        let len = notify.recv(&mut buf).unwrap();
        assert_eq!(&buf[..len], b"READY=1");
        if let Some(mut stdin) = host.0.stdin.take() {
            stdin.write_all(b"quit\n").unwrap();
        }
        let join = |path: &str| {
            let mut client =
                Client::connect_directory(&root.join(path), &revision, Scope::Internet).unwrap();
            wait_until(|| {
                client.frame(Instant::now(), None);
                client.status() != Status::Joining
            });
            client
        };
        let mut member = join("players/Blue");
        assert_eq!(member.name(), Some("Blue"));
        let visitor = join("public");
        if guests {
            assert!(visitor.name().unwrap().starts_with("Guest"));
        } else {
            assert_eq!(visitor.status(), Status::Offline);
        }
        assert!(
            Command::new("kill")
                .arg(if guests { "-INT" } else { "-TERM" })
                .arg(host.0.id().to_string())
                .status()
                .unwrap()
                .success()
        );
        wait_until(|| {
            member.frame(Instant::now(), None);
            member.status() == Status::Offline && host.0.try_wait().unwrap().is_some()
        });
        assert!(host.0.wait().unwrap().success());
    }
}
