// SPDX-License-Identifier: GPL-2.0-or-later
use std::{
    io::{self, BufRead},
    path::Path,
};
use surf_rooms::{Scope, relay::Relay};
#[path = "room_relay/arenas.rs"]
mod arenas;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().collect();
    let service = args.get(1).is_some_and(|s| s == "--service");
    let (scope, rest) = match &args[1 + usize::from(service)..] {
        [arg, rest @ ..] if arg == "--lan" => (Scope::Lan, rest),
        [arg, rest @ ..] if arg == "--internet" => (Scope::Internet, rest),
        rest => (Scope::Local, rest),
    };
    if service && (scope != Scope::Internet || !cfg!(target_os = "linux")) {
        return Err("--service requires Linux and --internet --directory".into());
    }
    let directory = rest.first().is_some_and(|s| s == "--directory");
    if scope == Scope::Internet && !directory {
        return Err("--internet requires --directory".into());
    }
    let rest = &rest[usize::from(directory)..];
    let public = rest.first().is_some_and(|s| s == "--guests");
    let [dir, addr, revision, capacity @ ..] = &rest[usize::from(public)..] else {
        return Err(
            "usage: room-relay [--lan] [--directory] SERVER_DIR IPV4:PORT COURSE_ID [SIZE]\n\
                    or: room-relay [--service] --internet --directory [--guests] SERVER_DIR IP:PORT COURSE_ID [SIZE]"
                .into(),
        );
    };
    let size = match capacity {
        [] => surf_rooms::DEFAULT_SIZE,
        [n] => n.parse()?,
        _ => return Err("expected one optional room size".into()),
    };
    // WOS_LOCAL_IPV4 belongs only to the service; invitation files, LAN and
    // interactive commands cannot opt into forwarding or change the endpoint.
    let local = if service {
        std::env::var_os("WOS_LOCAL_IPV4").filter(|ip| !ip.is_empty())
    } else {
        None
    };
    let relay = if let Some(ip) = local {
        let ip = ip.to_str().ok_or("invalid WOS_LOCAL_IPV4")?.parse()?;
        Relay::bind_forwarded(Path::new(dir), addr.parse()?, ip, revision, size)?
    } else {
        Relay::bind_in(Path::new(dir), addr.parse()?, revision, size, scope)?
    };
    let relay = if directory {
        arenas::configure(relay.directory())?
    } else {
        relay
    };
    let relay = match (
        std::env::var_os("WOS_CUP_CHECKER"),
        std::env::var_os("WOS_CUP_MAPS"),
    ) {
        (Some(exe), Some(maps)) => relay.verify_cups(Path::new(&exe), Path::new(&maps))?,
        (None, None) => relay,
        _ => return Err("Verified tournaments need both WOS_CUP_CHECKER and WOS_CUP_MAPS".into()),
    };
    // Only times this server checked itself are worth keeping.
    if let Some(file) = std::env::var_os("WOS_CUP_RESULTS").filter(|f| !f.is_empty()) {
        if std::env::var_os("WOS_CUP_CHECKER").is_none() {
            return Err("WOS_CUP_RESULTS needs verified tournaments".into());
        }
        // A full or broken disk takes the rankings away, never the lobby.
        if let Err(e) = relay.rank_cups(Path::new(&file)) {
            eprintln!("Running without tournament rankings: {e}");
        }
    }
    let relay = if public { relay.allow_guests()? } else { relay };
    let relay = if scope == Scope::Internet
        && let Some(socket) = std::env::var_os("WOS_LINKED_SOCKET").filter(|s| !s.is_empty())
    {
        relay.allow_linked(Path::new(&socket))?
    } else {
        relay
    };
    #[cfg(target_os = "linux")]
    if service {
        return service::run(&relay, revision, size, public).await;
    }
    println!("room ready {}", relay.address()?);
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if tx.blocking_send(line).is_err() {
                break;
            }
        }
    });
    let console = async {
        while let Some(line) = rx.recv().await {
            if line.trim() == "quit" {
                return;
            }
            relay.command(&line);
        }
        std::future::pending::<()>().await
    };
    tokio::select! { _=relay.serve()=>(), _=console=>() }
    relay.shutdown().await;
    Ok(())
}

#[cfg(target_os = "linux")]
mod service {
    use super::*;
    use std::{
        os::{
            linux::net::SocketAddrExt,
            unix::{
                ffi::OsStrExt,
                net::{SocketAddr, UnixDatagram},
            },
        },
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };

    static STOP: AtomicBool = AtomicBool::new(false);

    extern "C" fn request_stop(_: i32) {
        STOP.store(true, Ordering::Relaxed);
    }

    fn listen_for_stop() -> io::Result<()> {
        unsafe extern "C" {
            fn signal(sig: i32, handler: extern "C" fn(i32)) -> *const ();
        }
        // Linux SIGINT/SIGTERM. Install once, before readiness. The handler only
        // stores a lock-free flag; all QUIC and logging work stays on the runtime.
        for sig in [2, 15] {
            if unsafe { signal(sig, request_stop) } as usize == usize::MAX {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn notify_ready() -> io::Result<()> {
        let Some(path) = std::env::var_os("NOTIFY_SOCKET") else {
            return Ok(());
        };
        let addr = match path.as_bytes().strip_prefix(b"@") {
            Some(name) => SocketAddr::from_abstract_name(name)?,
            None => SocketAddr::from_pathname(path)?,
        };
        UnixDatagram::unbound()?.send_to_addr(b"READY=1", &addr)?;
        Ok(())
    }

    pub async fn run(
        relay: &Relay,
        revision: &str,
        size: usize,
        guests: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        listen_for_stop()?;
        notify_ready()?;
        println!(
            "room ready {} WSR6 revision={revision} size={size} guests={guests}",
            relay.address()?
        );
        let stop = async {
            while !STOP.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let result = tokio::select! {
            _ = stop => Ok(()),
            _ = relay.serve() => Err("relay stopped accepting connections".into()),
        };
        relay.shutdown().await;
        println!("room stopped");
        result
    }
}
