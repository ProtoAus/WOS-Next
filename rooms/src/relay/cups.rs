// SPDX-License-Identifier: GPL-2.0-or-later
//! One wall clock for the directory. Each negotiated stream has its own
//! command budget and a single replaceable snapshot, never a broadcast queue.
use super::{
    Connection, Duration, Instant, Rate, RecvStream, Result, Room, SendStream, Shared, timeout,
};
use crate::{
    cup::{Command, Snapshot},
    wire::{CUP_COMMAND, CUP_SNAPSHOT, negotiate_cup, read_cup, send_cup},
};
use tokio::sync::watch;

pub(super) struct Feed {
    latest: watch::Sender<Snapshot>,
    error: Option<&'static str>,
}
impl Feed {
    fn publish(&self, mut snapshot: Snapshot) {
        if let Some(reason) = self.error {
            snapshot.error = reason.into();
        }
        self.latest.send_if_modified(|last| {
            if *last == snapshot {
                return false;
            }
            *last = snapshot;
            true
        });
    }
}

impl Room {
    pub(super) fn leave_cup(&mut self, id: u32) {
        if let Some(peer) = self.peers.iter_mut().find(|p| p.id == id)
            && peer.cup.take().is_some()
        {
            self.referee.depart(id, Instant::now());
        }
    }
    fn subscribe(&mut self, id: u32) -> Result<watch::Receiver<Snapshot>> {
        let peer = self.peers.iter_mut().find(|p| p.id == id).ok_or("left")?;
        let member = &peer.member;
        // A guest's name is only good until the relay restarts.
        if matches!(member.identity, super::Identity::Linked(_))
            || self.invites.iter().any(|(_, name)| *name == member.name)
        {
            self.referee.introduce(id, &member.identity, &member.name);
        }
        self.referee
            .arrive(id, &member.identity, &member.name, Instant::now());
        let (latest, reader) = watch::channel(self.referee.snapshot(id, Instant::now()));
        peer.cup = Some(Feed {
            latest,
            error: None,
        });
        Ok(reader)
    }
    fn command(&mut self, id: u32, cmd: Command) -> Result<()> {
        let peer = self.peers.iter_mut().find(|p| p.id == id).ok_or("left")?;
        let feed = peer.cup.as_mut().ok_or("not subscribed")?;
        feed.error = self
            .referee
            .act(id, &peer.member.name, &peer.activity, cmd, Instant::now())
            .err();
        Ok(())
    }
}

pub(super) async fn clock(room: &Shared) {
    let mut cadence = tokio::time::interval(Duration::from_millis(100));
    loop {
        cadence.tick().await;
        cadence.reset();
        let mut room = room.lock().unwrap();
        let now = Instant::now();
        room.referee.tick(now);
        for peer in &room.peers {
            if let Some(feed) = &peer.cup {
                feed.publish(room.referee.snapshot(peer.id, now));
            }
            if let Some(ranks) = &peer.ranks {
                ranks.publish(room.referee.standings(peer.id));
            }
        }
    }
}

async fn commands(room: &Shared, id: u32, mut rx: RecvStream) -> Result<()> {
    let mut rate = Rate::new(24., 64.);
    loop {
        let text = read_cup(&mut rx, CUP_COMMAND).await?;
        // Everything queued during a stall arrives at once. Read it slower,
        // and let the stream window hold back the rest.
        while !rate.take(Instant::now()) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let cmd = Command::decode(&text).ok_or("invalid cup command")?;
        room.lock().unwrap().command(id, cmd)?;
    }
}

async fn snapshots(mut tx: SendStream, mut reader: watch::Receiver<Snapshot>) -> Result<()> {
    loop {
        let text = reader.borrow_and_update().encode();
        // A stalled reader only delays itself. The connection's own idle
        // timeout decides when it is gone.
        send_cup(&mut tx, &text, CUP_SNAPSHOT).await?;
        reader.changed().await?;
    }
}

pub(super) async fn offer(room: &Shared, id: u32, conn: &Connection) -> Result<()> {
    let (mut tx, mut rx) = conn.open_bi().await?;
    tx.set_priority(-1)?;
    timeout(Duration::from_secs(5), negotiate_cup(&mut tx, &mut rx)).await??;
    let reader = room.lock().unwrap().subscribe(id)?;
    let result = tokio::select! {
        result = commands(room, id, rx) => result,
        result = snapshots(tx, reader) => result,
    };
    room.lock().unwrap().leave_cup(id);
    // Without this stream the racer would sit in the lobby, out of their own
    // tournament. Close, so that their game reconnects and takes it up again.
    conn.close(0u32.into(), b"tournament stream ended");
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_deduplicates_and_coalesces_without_losing_the_latest_error() {
        let snapshot = Snapshot {
            me: 51,
            ..Default::default()
        };
        let (latest, mut reader) = watch::channel(snapshot.clone());
        let mut feed = Feed {
            latest,
            error: None,
        };
        feed.publish(snapshot.clone());
        assert!(!reader.has_changed().unwrap());
        feed.error = Some("not ready");
        feed.publish(snapshot.clone());
        feed.error = Some("wrong round");
        feed.publish(snapshot.clone());
        assert_eq!(reader.borrow_and_update().error, "wrong round");
        feed.publish(snapshot.clone());
        assert!(!reader.has_changed().unwrap());
        feed.error = None;
        feed.publish(snapshot.clone());
        assert_eq!(*reader.borrow_and_update(), snapshot);
    }
}
