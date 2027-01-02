// SPDX-License-Identifier: GPL-2.0-or-later
//! Even movement out of frames that arrive when they can. Nothing here is
//! sent back or judged by: it only says when and where things are drawn.
use super::*;

/// The match's own clock as shown, in milliseconds. It runs with the real one
/// and leans towards the frames, a few of which are always early or late.
#[derive(Default)]
pub(super) struct Pace {
    pub at: f64,
    seen: Option<Instant>,
}
impl Pace {
    /// Without news for longer than this, time stands still.
    const WAIT: f64 = 75.;
    pub fn start(at: u32) -> Self {
        Self {
            at: at.into(),
            seen: None,
        }
    }
    /// The last frame is from `latest` and came at `received`. How far the
    /// clock moved, in milliseconds.
    pub fn step(&mut self, now: Instant, latest: u32, received: Instant) -> f64 {
        let since = |t| now.saturating_duration_since(t).as_secs_f64() * 1000.;
        let dt = self.seen.map_or(0., since);
        self.seen = Some(now);
        let newest = f64::from(latest) + Self::WAIT;
        let goal = (f64::from(latest) + since(received)).min(newest);
        let off = goal - self.at - dt;
        let next = if off.abs() > 100. {
            goal
        } else {
            self.at + dt + off * (1. - (-dt / 250.).exp())
        };
        let moved = (next.min(newest) - self.at).max(0.);
        self.at += moved;
        moved
    }
    /// Seconds for what only has to keep moving: small enough to stay exact
    /// however long the match has been up.
    pub fn seconds(ms: f64) -> f32 {
        (ms.rem_euclid(2_097_152.) * 0.001) as f32
    }
}

/// Everybody else is drawn ahead of the last frame along a straight line. A
/// new frame that disagrees moves them over, it does not move them at once.
#[derive(Default)]
pub(super) struct Drift {
    frame: u32,
    riders: Vec<Seen>,
}
struct Seen {
    id: u32,
    life: u32,
    pos: V,
    vel: V,
    off: V,
    kept: bool,
}
impl Drift {
    pub fn clear(&mut self) {
        self.riders.clear();
    }
    /// `ms` since the last picture, and the frame this one is made from.
    pub fn ease(&mut self, s: &mut Snapshot, frame: u32, ms: f32) {
        let fresh = frame != self.frame;
        self.frame = frame;
        self.riders.iter_mut().for_each(|d| d.kept = false);
        for r in s.riders.iter_mut().filter(|r| r.alive) {
            let found = self.riders.iter().position(|d| d.id == r.id);
            let i = found.unwrap_or_else(|| {
                self.riders.push(Seen {
                    id: r.id,
                    life: r.life.wrapping_sub(1),
                    pos: r.pos,
                    vel: r.vel,
                    off: [0.; 3],
                    kept: true,
                });
                self.riders.len() - 1
            });
            let d = &mut self.riders[i];
            if d.life != r.life {
                d.off = [0.; 3];
            } else if fresh {
                let due = add(d.pos, scale(d.vel, ms * 0.001));
                let off = sub(due, r.pos);
                d.off = if length(off) < 48. { off } else { [0.; 3] };
            }
            d.off = scale(d.off, (-ms / 60.).exp());
            r.pos = add(r.pos, d.off);
            (d.life, d.pos, d.vel, d.kept) = (r.life, r.pos, r.vel, true);
        }
        self.riders.retain(|d| d.kept);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame every 30 ms that arrives up to 6 ms late, 400 pictures a second.
    fn run(mut each: impl FnMut(f64, u32, f64)) {
        let start = Instant::now();
        let mut pace = Pace::start(900);
        let late = |k: u32| f64::from(k * 7919 % 7);
        for i in 0..2400 {
            let real = f64::from(i) * 2.5;
            let arrived = (0..).take_while(|&k| f64::from(k * 30) + late(k) <= real);
            let k = arrived.last().unwrap();
            let at = |ms: f64| start + Duration::from_secs_f64(ms * 0.001);
            let moved = pace.step(at(real), 900 + 30 * k, at(f64::from(k * 30) + late(k)));
            each(pace.at, 900 + 30 * k, moved);
        }
    }
    #[test]
    fn the_shown_clock_is_even_while_frames_come_early_and_late() {
        let mut last = 0.;
        let mut count = 0;
        run(|at, latest, moved| {
            assert!(at >= last && at <= f64::from(latest) + Pace::WAIT);
            (last, count) = (at, count + 1);
            if count > 400 {
                assert!((moved - 2.5).abs() < 0.08, "{count} {moved}");
                assert!((at - f64::from(latest)).abs() < 40.);
            }
        });
        // A gap stops it, and after that it starts again from the new frame.
        let start = Instant::now();
        let mut p = Pace::start(0);
        for ms in (0..2000).step_by(5) {
            p.step(start + Duration::from_millis(ms), 0, start);
        }
        assert_eq!(p.at, Pace::WAIT);
        let late = start + Duration::from_secs(2);
        p.step(late, 1950, late);
        assert_eq!(p.at, 1950.);
    }
    #[test]
    fn another_rider_turns_without_a_jump_and_a_teleport_is_one() {
        let mut drift = Drift::default();
        let rider = |ms: f64| {
            // Round in a circle at 900 units a second.
            let (s, c) = (ms * 0.0018).sin_cos();
            let at = [500. * c, 500. * s, 0.].map(|v| v as f32);
            let vel = [-900. * s, 900. * c, 0.].map(|v| v as f32);
            (at, vel)
        };
        let mut last: Option<V> = None;
        let mut count = 0;
        run(|at, latest, moved| {
            let (pos, vel) = rider(latest.into());
            let lead = (at - f64::from(latest)) as f32 * 0.001;
            let mut s = Snapshot {
                riders: vec![Rider {
                    id: 2,
                    life: 1,
                    alive: true,
                    pos: add(pos, scale(vel, lead)),
                    vel,
                    ..Default::default()
                }],
                ..Default::default()
            };
            drift.ease(&mut s, latest, moved as f32);
            let shown = s.riders[0].pos;
            count += 1;
            if let Some(last) = last.filter(|_| count > 400) {
                let step = length(sub(shown, last));
                assert!((step - 2.25).abs() < 0.35, "{count}: {step}");
                assert!(length(sub(shown, rider(at).0)) < 4.);
            }
            last = Some(shown);
        });
        let mut s = Snapshot {
            riders: vec![Rider {
                id: 2,
                life: 1,
                alive: true,
                pos: [9000., 0., 0.],
                ..Default::default()
            }],
            ..Default::default()
        };
        drift.ease(&mut s, 1, 2.);
        assert_eq!(s.riders[0].pos, [9000., 0., 0.]);
    }
    #[test]
    fn time_for_movement_stays_fine_after_days() {
        let days = 9. * 86_400_000.;
        let step = Pace::seconds(days + 1.) - Pace::seconds(days);
        assert!((step - 0.001).abs() < 0.0002, "{step}");
    }
}
