// SPDX-License-Identifier: GPL-2.0-or-later
use std::{
    io::{self, BufRead},
    path::Path,
};
use surf_rooms::{Scope, relay::Relay};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().collect();
    let (scope, rest) = match &args[1..] {
        [arg, rest @ ..] if arg == "--lan" => (Scope::Lan, rest),
        rest => (Scope::Local, rest),
    };
    let directory = rest.first().is_some_and(|s| s == "--directory");
    let [dir, addr, revision, capacity @ ..] = &rest[usize::from(directory)..] else {
        return Err(
            "usage: room-relay [--lan] [--directory] SERVER_DIR IPV4:PORT COURSE_ID [SIZE]".into(),
        );
    };
    let size = match capacity {
        [] => surf_rooms::DEFAULT_SIZE,
        [n] => n.parse()?,
        _ => return Err("expected one optional room size".into()),
    };
    let relay = Relay::bind_in(Path::new(dir), addr.parse()?, revision, size, scope)?;
    let relay = if directory { relay.directory() } else { relay };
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
