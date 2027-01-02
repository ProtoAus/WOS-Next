// SPDX-License-Identifier: GPL-2.0-or-later
//! One latest pose per rider. No per-pair timer or unbounded outgoing queue.
use super::{Duration, Instant, Room, Shared, directory};
use directory::{BATCH, RECORD};

const WINDOW: Duration = Duration::from_millis(8);
const DISTANT: Duration = Duration::from_millis(180);
const RECENT: Duration = Duration::from_millis(450);

fn far(a: [f32; 3], b: [f32; 3]) -> bool {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    // The desktop has already faded these riders out at 3200 units. Leave
    // headroom for players approaching each other before the next heartbeat.
    d.iter().map(|x| x * x).sum::<f32>() > 6144. * 6144.
}

pub(super) async fn run(room: &Shared) {
    let dirty = room.lock().unwrap().dirty.clone();
    loop {
        dirty.notified().await;
        tokio::time::sleep(WINDOW).await;
        flush(&mut room.lock().unwrap(), Instant::now());
    }
}

fn flush(room: &mut Room, now: Instant) {
    let mut heartbeat = [false; super::CAPACITY];
    for (i, from) in room.peers.iter_mut().enumerate() {
        if from.pending && from.far_sent.is_none_or(|at| now - at >= DISTANT) {
            heartbeat[i] = true;
            from.far_sent = Some(now);
        }
    }
    for to in &room.peers {
        if to.activity.epoch == 0 {
            continue;
        }
        let eye = to
            .pose
            .filter(|(at, _)| now - *at < RECENT)
            .map(|(_, s)| s.pose.feet);
        let mut packet = Vec::new();
        for (i, from) in room.peers.iter().enumerate() {
            if !from.pending || from.id == to.id || !to.activity.same_map(&from.activity) {
                continue;
            }
            let Some((at, sample)) = from.pose else {
                continue;
            };
            if now - at >= RECENT
                || (!heartbeat[i]
                    && eye.is_some_and(|e| far(e, sample.pose.feet))
                    && !room.referee.follows(to.id, from.id))
            {
                continue;
            }
            if packet.is_empty() {
                packet.reserve(room.peers.len().min(BATCH) * RECORD);
            }
            sample.append(&mut packet);
            packet.extend(from.activity.epoch.to_le_bytes());
            packet.extend(to.activity.epoch.to_le_bytes());
            if packet.len() == BATCH * RECORD {
                let _ = to.conn.send_datagram(std::mem::take(&mut packet).into());
            }
        }
        if !packet.is_empty() {
            let _ = to.conn.send_datagram(packet.into());
        }
    }
    for p in &mut room.peers {
        p.pending = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_full_rate_beyond_the_render_radius() {
        assert!(!far([0.; 3], [4096., 0., 0.]));
        assert!(!far([1., 0., 0.], [6145., 0., 0.]));
        assert!(far([0.; 3], [4096., 4096., 4096.]));
        assert!(BATCH * RECORD < 1100);
    }
}
