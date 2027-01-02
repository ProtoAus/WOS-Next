// SPDX-License-Identifier: GPL-2.0-or-later
//! Each match samples the current membership under the directory lock, then
//! runs its (possibly blocking) mover on its own thread without that lock.
use super::{
    Connection, Duration, Instant, Rate, RecvStream, Relay, Result, Room, SendStream, Shared,
    timeout,
};
use crate::{
    arena::{Driver, Input, LIMIT, Mode, STEP_MS, Seat},
    wire::arena as wire,
};
use bytes::Bytes;
use std::{
    sync::{Arc, Mutex, Weak, mpsc},
    thread,
};
use tokio::sync::watch;

type Update = (u32, Bytes);

pub(super) struct Feed {
    latest: watch::Sender<Update>,
    pub(super) inputs: Vec<Input>,
}

impl Relay {
    /// Opt in before serving. Drivers are in Battle, Bomb order; the practice
    /// protocol never grants a second player stream.
    pub fn arenas(self, drivers: [Box<dyn Driver>; 2]) -> Self {
        let mut room = self.room.lock().unwrap();
        for (mode, driver) in Mode::BOTH.into_iter().zip(drivers) {
            let slot = &mut room.arenas[mode as usize];
            if slot.is_some() {
                continue;
            }
            let (wake, idle) = mpsc::sync_channel(1);
            let weak = Arc::downgrade(&self.room);
            if thread::Builder::new()
                .name(mode.key().into())
                .spawn(move || Worker { room: weak, mode }.run(driver, idle))
                .is_ok()
            {
                *slot = Some(wake);
            }
        }
        drop(room);
        self
    }
}

impl Room {
    fn modes(&self) -> u8 {
        Mode::BOTH
            .into_iter()
            .filter(|&m| self.arenas[m as usize].is_some())
            .fold(0, |mask, mode| mask | wire::bit(mode))
    }

    pub(super) fn admit_arena(&self, id: u32, mode: Mode) -> Result<()> {
        let wake = self.arenas[mode as usize]
            .as_ref()
            .ok_or("arena unavailable")?;
        if !self.peers.iter().any(|p| p.id == id && p.arena.is_some())
            || self
                .peers
                .iter()
                .filter(|p| p.id != id && p.activity.arena_mode() == Some(mode))
                .count()
                >= LIMIT
        {
            return Err("arena unavailable".into());
        }
        // A wake already pending is enough. Activity is committed under the
        // same lock, before the worker can sample its first set of seats.
        if let Err(mpsc::TrySendError::Disconnected(_)) = wake.try_send(()) {
            return Err("arena stopped".into());
        }
        Ok(())
    }

    fn subscribe_arena(&mut self, id: u32) -> Result<watch::Receiver<Update>> {
        let (latest, reader) = watch::channel((0, Bytes::from(vec![self.modes()])));
        let p = self.peers.iter_mut().find(|p| p.id == id).ok_or("left")?;
        if self.arenas.iter().all(Option::is_none) || p.arena.is_some() {
            return Err("no second arena stream".into());
        }
        p.arena = Some(Feed {
            latest,
            inputs: vec![],
        });
        Ok(reader)
    }
}

struct Worker {
    room: Weak<Mutex<Room>>,
    mode: Mode,
}

impl Worker {
    fn run(&self, mut driver: Box<dyn Driver>, idle: mpsc::Receiver<()>) {
        let step = Duration::from_millis(STEP_MS.into());
        while idle.recv().is_ok() {
            let mut previous = Vec::<(u32, u32)>::with_capacity(LIMIT);
            let mut publish = true;
            let mut next = Instant::now();
            loop {
                let Some(room) = self.room.upgrade() else {
                    return;
                };
                let mut seats = Vec::with_capacity(LIMIT);
                let mut recipients = Vec::with_capacity(LIMIT);
                for p in &mut room.lock().unwrap().peers {
                    if p.activity.arena_mode() != Some(self.mode) {
                        continue;
                    }
                    // A -> B -> A can fit between two ticks. Give the driver
                    // one departure before reusing the same connection id;
                    // keep the new epoch's commands for the following tick.
                    if previous
                        .iter()
                        .any(|&(id, epoch)| id == p.id && epoch != p.activity.epoch)
                    {
                        continue;
                    }
                    let Some(feed) = p.arena.as_mut() else {
                        continue;
                    };
                    seats.push(Seat {
                        id: p.id,
                        rtt_ms: p.conn.rtt().as_millis().min(u32::MAX.into()) as u32,
                        inputs: std::mem::take(&mut feed.inputs),
                    });
                    recipients.push((p.id, p.activity.epoch));
                }
                // Deliver one empty tick on departure, not a continuous idle
                // simulation. A coalesced wake may already be obsolete.
                if previous.is_empty() && seats.is_empty() {
                    break;
                }
                let Ok(snapshot) = driver.tick(&seats) else {
                    return;
                };
                if seats.is_empty() {
                    break;
                }
                previous = recipients;
                if snapshot.mode != self.mode {
                    return;
                }
                if publish {
                    let mut body = vec![0];
                    body.extend(snapshot.encode());
                    if body.len() > wire::UPDATE {
                        return;
                    }
                    let room = room.lock().unwrap();
                    body[0] = room.modes();
                    let bytes = Bytes::from(body);
                    for p in &room.peers {
                        if previous.contains(&(p.id, p.activity.epoch))
                            && let Some(feed) = &p.arena
                        {
                            feed.latest.send_replace((p.activity.epoch, bytes.clone()));
                        }
                    }
                }
                publish = !publish;
                drop(room);
                next = (next + step).max(Instant::now());
                thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        }
    }
}

// A failed driver must no longer be advertised or admit any more riders.
// Keep chat and the other driver independent.
impl Drop for Worker {
    fn drop(&mut self) {
        let Some(room) = self.room.upgrade() else {
            return;
        };
        let mut room = room.lock().unwrap();
        room.arenas[self.mode as usize] = None;
        let status = Bytes::from(vec![room.modes()]);
        for p in &room.peers {
            if let Some(feed) = &p.arena {
                feed.latest.send_replace((0, status.clone()));
            }
        }
    }
}

fn enqueue(pending: &mut Vec<Input>, input: Input) {
    if pending.len() == wire::PENDING {
        // A delayed burst must not replay seconds of movement. Retain
        // attack edges in preference to superseded steering updates.
        let oldest = pending.iter().position(|i| i.press == 0).unwrap_or(0);
        pending.remove(oldest);
    }
    pending.push(input);
}

async fn commands(room: &Shared, id: u32, mut rx: RecvStream) -> Result<()> {
    // Allow a delayed client send window (8192 bytes, 35 per command) to
    // arrive together. Only a bounded batch reaches the mover below.
    let mut rate = Rate::new(160., 256.);
    loop {
        let (epoch, body) = wire::read(&mut rx, wire::INPUT).await?;
        if !rate.take(Instant::now()) {
            return Err("arena input rate".into());
        }
        let input = Input::decode(&body).ok_or("bad arena command")?;
        let mut room = room.lock().unwrap();
        let p = room.peers.iter_mut().find(|p| p.id == id).ok_or("left")?;
        if epoch != p.activity.epoch || p.activity.arena_mode().is_none() {
            continue;
        }
        enqueue(&mut p.arena.as_mut().ok_or("not subscribed")?.inputs, input);
    }
}

async fn snapshots(mut tx: SendStream, mut reader: watch::Receiver<Update>) -> Result<()> {
    loop {
        let (epoch, body) = reader.borrow_and_update().clone();
        timeout(Duration::from_secs(5), wire::write(&mut tx, epoch, &body)).await??;
        reader.changed().await?;
    }
}

pub(super) async fn serve(
    room: &Shared,
    id: u32,
    conn: &Connection,
    mut tx: SendStream,
    mut rx: RecvStream,
) -> Result<()> {
    timeout(Duration::from_secs(5), wire::answer(&mut tx, &mut rx)).await??;
    conn.set_send_window(wire::UPDATE as u64);
    let reader = room.lock().unwrap().subscribe_arena(id)?;
    let result = tokio::select! {
        result = commands(room, id, rx) => result,
        result = snapshots(tx, reader) => result,
    };
    if let Some(p) = room.lock().unwrap().peers.iter_mut().find(|p| p.id == id) {
        p.arena = None;
        if p.activity.arena_mode().is_some() {
            conn.close(0u32.into(), b"arena stream closed");
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_steering_keeps_edges_and_the_latest_input_in_order() {
        let mut pending = vec![];
        for seq in 1..=250 {
            let press = match seq {
                1 => 1,
                50 => 2,
                _ => 0,
            };
            enqueue(
                &mut pending,
                Input {
                    seq,
                    press,
                    ..Default::default()
                },
            );
            assert!(pending.len() <= wire::PENDING);
        }
        assert_eq!((pending[0].seq, pending[1].seq), (1, 50));
        assert_eq!(pending.last().unwrap().seq, 250);
        assert!(pending.windows(2).all(|pair| pair[0].seq < pair[1].seq));
    }
}
