// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Client, Connection, Duration, Mail, Mutex, Result, Status, mpsc, timeout, watch};
use crate::{
    arena::{Input, LIMIT, Mode, Snapshot},
    wire::arena as wire,
};

pub(super) struct Feed {
    modes: u8,
    pub(super) commands: mpsc::Sender<(u32, Input)>,
    pub(super) snapshot: Option<(u32, Snapshot)>,
}

impl Client {
    /// Connection generation shared with the roster and authoritative riders.
    pub fn arena_id(&self) -> u32 {
        if self.directory { self.id } else { 0 }
    }

    /// A negotiated, healthy driver. A full match is still available to its riders.
    pub fn arena_available(&self, mode: Mode) -> bool {
        self.status == Status::Online
            && self
                .arena
                .as_ref()
                .is_some_and(|f| !f.commands.is_closed() && f.modes & wire::bit(mode) != 0)
    }

    // Advisory only: the relay repeats this check at the activity boundary.
    pub(super) fn can_join_arena(&self, mode: Mode) -> bool {
        self.arena_available(mode)
            && self
                .members
                .iter()
                .filter(|p| p.activity.arena_mode() == Some(mode))
                .count()
                < LIMIT
    }

    /// True means queued. Input may follow publish immediately.
    pub fn arena_send(&self, input: Input) -> bool {
        let Some(mode) = self.activity.arena_mode() else {
            return false;
        };
        self.arena_available(mode)
            && Input::decode(&input.encode()) == Some(input)
            && self.arena.as_ref().is_some_and(|f| {
                // Reserve space for press edges during movement backpressure.
                (input.press != 0 || f.commands.capacity() > 2)
                    && f.commands.try_send((self.activity.epoch, input)).is_ok()
            })
    }

    pub fn arena_snapshot(&self) -> Option<&Snapshot> {
        let feed = self.arena.as_ref()?;
        let (epoch, snapshot) = feed.snapshot.as_ref()?;
        (!feed.commands.is_closed()
            && feed.modes & wire::bit(snapshot.mode) != 0
            && self.activity.epoch == *epoch
            && self.activity.arena_mode() == Some(snapshot.mode)
            && self.map_acknowledged())
        .then_some(snapshot)
    }
}

pub(super) async fn stream(
    conn: &Connection,
    mail: &Mutex<Mail>,
    mut epochs: watch::Receiver<u32>,
    opened: tokio::sync::oneshot::Sender<()>,
) -> Result<()> {
    let (mut tx, mut rx) = conn.open_bi().await?;
    let _ = opened.send(());
    timeout(Duration::from_secs(5), wire::negotiate(&mut tx, &mut rx)).await??;
    conn.set_receive_window((wire::UPDATE as u32).into());
    let (commands, mut queue) = mpsc::channel::<(u32, Input)>(wire::PENDING);
    let read = async {
        loop {
            let (epoch, body) = wire::read(&mut rx, wire::UPDATE).await?;
            let (&modes, data) = body.split_first().ok_or("missing arena capabilities")?;
            let snapshot = if epoch == 0 && data.is_empty() {
                None
            } else {
                let s = Snapshot::decode(data).ok_or("invalid arena snapshot")?;
                if epoch == 0 || modes & wire::bit(s.mode) == 0 {
                    return Err("unexpected arena snapshot".into());
                }
                Some((epoch, s))
            };
            mail.lock().unwrap().arena = Some(Feed {
                modes,
                commands: commands.clone(),
                snapshot,
            });
        }
    };
    let write = async {
        // Pace high render rates, but never replace a queued attack with a
        // later aim update. Only drain one bounded batch on each wakeup.
        let mut cadence = tokio::time::interval(Duration::from_millis(8));
        cadence.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        while let Some((mut epoch, mut input)) = queue.recv().await {
            cadence.tick().await;
            for _ in 1..wire::PENDING {
                if input.press != 0 {
                    break;
                }
                let Ok(next) = queue.try_recv() else { break };
                (epoch, input) = next;
            }
            // Map changes and this stream can arrive in either order.
            if *epochs.wait_for(|seen| *seen >= epoch).await? == epoch {
                wire::write(&mut tx, epoch, &input.encode()).await?;
            }
        }
        Ok(())
    };
    tokio::select! { result = read => result, result = write => result }
}
