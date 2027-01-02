// SPDX-License-Identifier: GPL-2.0-or-later
//! Streams a player may open besides the ordinary one. The first four bytes
//! say which it is. Losing or refusing one never touches the others.
use super::{Connection, Duration, RecvStream, Result, SendStream, Shared, arenas, ranks, timeout};
use crate::wire::{RANKS_VERSION, arena};
use tokio::task::JoinSet;

// No client opens one again. Somebody else's should not go on forever.
const MOST: usize = 4;

pub(super) async fn accept(room: &Shared, id: u32, conn: &Connection, open: u32) -> Result<()> {
    conn.set_max_concurrent_bi_streams((1 + open).into());
    let mut tasks = JoinSet::new();
    for _ in 0..MOST {
        let (tx, rx) = conn.accept_bi().await?;
        let (room, conn) = (room.clone(), conn.clone());
        tasks.spawn(async move {
            let _ = serve(&room, id, &conn, tx, rx).await;
        });
    }
    while tasks.join_next().await.is_some() {}
    Ok(())
}

async fn serve(
    room: &Shared,
    id: u32,
    conn: &Connection,
    tx: SendStream,
    mut rx: RecvStream,
) -> Result<()> {
    let mut version = [0; 4];
    timeout(Duration::from_secs(5), rx.read_exact(&mut version)).await??;
    if &version == arena::VERSION {
        arenas::serve(room, id, conn, tx, rx).await
    } else if &version == RANKS_VERSION {
        ranks::serve(room, id, tx, rx).await
    } else {
        Err("unknown stream".into())
    }
}
