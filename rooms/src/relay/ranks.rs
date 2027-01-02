// SPDX-License-Identifier: GPL-2.0-or-later
//! Rankings for one player: a hello or a new name in, the latest standings
//! out. Only the newest state waits for a slow reader, never a queue.
use super::{Duration, Instant, Rate, RecvStream, Result, Room, SendStream, Shared, timeout};
use crate::{
    cup::ladder::{Hello, Standings},
    wire::{HELLO, RANKS, read_cup, send_cup},
};
use tokio::sync::watch;

pub(super) struct Feed {
    latest: watch::Sender<(Standings, &'static str)>,
    error: &'static str,
}
impl Feed {
    pub(super) fn publish(&self, standings: Standings) {
        self.latest.send_if_modified(|last| {
            if last.0 == standings && last.1 == self.error {
                return false;
            }
            *last = (standings, self.error);
            true
        });
    }
}

impl Room {
    fn hello(&mut self, id: u32, hello: Hello) {
        let error = if self.linked_as(&hello.name) {
            "That name is taken or not allowed."
        } else {
            self.referee
                .identify(id, hello.key.as_ref(), &hello.name)
                .err()
                .unwrap_or_default()
        };
        if !error.is_empty() && self.referee.standings(id).me.is_none() {
            // A name that is not free must not cost a guest their results.
            let _ = self.referee.identify(id, hello.key.as_ref(), "");
        }
        // One name everywhere: in the lobby too, not only in the rankings.
        if let Some(me) = self.referee.standings(id).me.filter(|me| me.guest) {
            self.show_as(id, &me.name);
        }
        if let Some(feed) = self
            .peers
            .iter_mut()
            .find(|p| p.id == id)
            .and_then(|p| p.ranks.as_mut())
        {
            feed.error = error;
            feed.publish(self.referee.standings(id));
        }
    }
    fn subscribe_ranks(&mut self, id: u32) -> Result<watch::Receiver<(Standings, &'static str)>> {
        let peer = self.peers.iter_mut().find(|p| p.id == id).ok_or("left")?;
        if peer.ranks.is_some() {
            return Err("no second rankings stream".into());
        }
        let (latest, reader) = watch::channel(Default::default());
        peer.ranks = Some(Feed { latest, error: "" });
        Ok(reader)
    }
}

async fn names(room: &Shared, id: u32, mut rx: RecvStream) -> Result<()> {
    let mut rate = Rate::new(0.5, 4.);
    loop {
        let text = read_cup(&mut rx, HELLO).await?;
        while !rate.take(Instant::now()) {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let hello = Hello::decode(&text).ok_or("invalid rankings hello")?;
        room.lock().unwrap().hello(id, hello);
    }
}

async fn standings(
    mut tx: SendStream,
    mut reader: watch::Receiver<(Standings, &'static str)>,
) -> Result<()> {
    loop {
        reader.changed().await?;
        let (standings, error) = reader.borrow_and_update().clone();
        // The reason goes first and may be empty.
        let text = format!("{error}\n{}", standings.encode());
        send_cup(&mut tx, &text, RANKS).await?;
    }
}

pub(super) async fn serve(
    room: &Shared,
    id: u32,
    tx: SendStream,
    mut rx: RecvStream,
) -> Result<()> {
    tx.set_priority(-2)?;
    let hello = timeout(Duration::from_secs(5), read_cup(&mut rx, HELLO)).await??;
    let hello = Hello::decode(&hello).ok_or("invalid rankings hello")?;
    let reader = {
        let mut room = room.lock().unwrap();
        let mut reader = room.subscribe_ranks(id)?;
        room.hello(id, hello);
        // Also an empty list is an answer: this server has rankings.
        reader.mark_changed();
        reader
    };
    let result = tokio::select! {
        result = names(room, id, rx) => result,
        result = standings(tx, reader) => result,
    };
    if let Some(p) = room.lock().unwrap().peers.iter_mut().find(|p| p.id == id) {
        p.ranks = None;
    }
    result
}
