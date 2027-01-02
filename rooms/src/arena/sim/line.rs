// SPDX-License-Identifier: GPL-2.0-or-later
//! Commands are made one every 15 ms and used one every 15 ms, but on the way
//! they bunch up. One that is left out, or used twice, moves its rider a step
//! away from where that player is already drawn; so they wait here in order.
use super::*;

/// A command may have to wait this many ticks where the connection needs it.
const MOST: usize = 3;
/// How long an unused place in the line is kept: some four seconds.
const WATCH: u32 = 256;

pub(super) struct Line {
    waiting: VecDeque<Input>,
    /// How many may be left for the next tick. One of them costs 15 ms.
    keep: usize,
    least: usize,
    ticks: u32,
}
impl Default for Line {
    fn default() -> Self {
        Self {
            waiting: VecDeque::new(),
            keep: 1,
            least: usize::MAX,
            ticks: 0,
        }
    }
}
impl Line {
    /// The commands this tick goes by, oldest first: nearly always one. None
    /// if it is late; several if more have come than may wait.
    pub fn next(&mut self, new: &[Input], ack: u32, round: u32) -> impl Iterator<Item = Input> {
        self.waiting.retain(|cmd| cmd.round == round);
        for &cmd in new {
            let last = self.waiting.back().map_or(ack, |cmd| cmd.seq);
            let sane = [cmd.yaw, cmd.pitch, cmd.forward, cmd.side];
            if cmd.seq > last && cmd.round == round && sane.into_iter().all(f32::is_finite) {
                self.waiting.push_back(cmd);
            }
        }
        let count = self.waiting.len();
        let left = count.saturating_sub(1);
        if count == 0 {
            self.keep = (self.keep + 1).min(MOST);
        }
        self.least = self.least.min(left);
        self.ticks += 1;
        if self.ticks == WATCH {
            if self.least > 1 {
                self.keep = self.least - 1;
            }
            (self.ticks, self.least) = (0, usize::MAX);
        }
        self.waiting
            .drain(..count.min(1) + left.saturating_sub(self.keep))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minute of commands that are `travel(n)` ms on the way. How often the
    /// match left one out or had none, and how many waited at the end.
    fn minute(travel: impl Fn(u32) -> f32) -> (u32, usize) {
        let mut line = Line::default();
        let (mut ack, mut sent, mut off, mut last) = (0, 1, 0, 0.);
        for tick in 20..4020 {
            let now = tick as f32 * 15.;
            let mut new = vec![];
            loop {
                // In order, as a stream delivers them.
                let due = (sent as f32 * 15. + travel(sent)).max(last);
                if due > now {
                    break;
                }
                last = due;
                new.push(Input {
                    seq: sent,
                    ..Default::default()
                });
                sent += 1;
            }
            let used: Vec<_> = line.next(&new, ack, 0).map(|cmd| cmd.seq).collect();
            assert!(
                used.iter()
                    .enumerate()
                    .all(|(i, &seq)| seq == ack + 1 + i as u32)
            );
            ack = used.last().copied().unwrap_or(ack);
            if tick > 30 {
                off += used.len().abs_diff(1) as u32;
            }
        }
        (off, line.waiting.len())
    }
    fn noise(n: u32) -> f32 {
        (n.wrapping_mul(2_654_435_761) >> 16) as f32 / 65_536.
    }
    #[test]
    fn a_wobble_on_the_way_does_not_cost_or_repeat_a_step() {
        // Right on the edge between two ticks, where every wobble counts.
        let (off, waits) = minute(|n| 15. + 6. * (noise(n) - 0.5));
        assert!(off <= 1 && waits <= 1, "{off} {waits}");
        let (off, waits) = minute(|n| 40. + 30. * noise(n));
        assert!(off <= 4 && waits <= 3, "{off} {waits}");
        let (off, waits) = minute(|_| 7.);
        assert!(off == 0 && waits <= 1, "{off} {waits}");
    }
    #[test]
    fn a_stall_is_made_up_for_at_once_and_then_forgotten() {
        let stall = |n: u32| {
            if (900..920).contains(&n) {
                15. * (920 - n) as f32
            } else {
                0.
            }
        };
        let (off, waits) = minute(|n| 7. + stall(n));
        assert!((20..=42).contains(&off) && waits <= 3, "{off} {waits}");
        let mut line = Line::default();
        let burst: Vec<_> = (1..=40)
            .map(|seq| Input {
                seq,
                ..Default::default()
            })
            .collect();
        assert_eq!(line.next(&burst, 0, 0).count(), 39);
        assert_eq!(line.next(&[], 39, 0).count(), 1);
        // Nothing twice, and nothing from before the round.
        assert_eq!(line.next(&burst, 40, 0).count(), 0);
        line.next(&burst, 0, 0).count();
        assert_eq!(line.next(&[], 39, 1).count(), 0);
    }
}
