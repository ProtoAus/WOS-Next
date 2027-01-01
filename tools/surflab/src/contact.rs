// SPDX-License-Identifier: GPL-2.0-or-later
//! Observed local geometry, not BSP face identities. Positions refer to the feet
//! at the end of the contact tick, never to an exact floating-point hit point.
use crate::adviser::{Ride, SPAN};
use crate::sim::{Guide, Sample};
use wosnext::V;

pub const LEAD: usize = SPAN / 2;
const TOL: usize = 4;
const RADIUS: f32 = 96.;
fn diff(a: V, b: V) -> V {
    std::array::from_fn(|j| a[j] - b[j])
}
fn dot(a: V, b: V) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn length(x: V) -> f32 {
    dot(x, x).sqrt()
}
fn valid(n: V) -> bool {
    // The HUD also counts undersides. Our upright steering target does not.
    (0.1..0.7).contains(&n[2]) && (dot(n, n) - 1.).abs() < 0.01
}
#[derive(Clone, Copy, Debug)]
pub struct Target {
    entry: Sample,
    exit: Sample,
}
#[derive(Clone, Copy, Debug)]
pub struct Match {
    pub offset: isize,
    pub miss: f32,
    pub score: f32,
    pub attack: f32,
}
impl Target {
    pub fn from_guide(g: &Guide, board: usize) -> Option<Self> {
        let at = board.checked_sub(LEAD)?;
        let end = at + SPAN;
        if end >= g.frames.len() {
            return None;
        }
        let frames: Vec<_> = (at..end)
            .map(|j| Sample {
                p: g.frames[j],
                normal: g.normals[j],
            })
            .collect();
        let target = Self {
            entry: frames[LEAD],
            exit: frames[SPAN - 1],
        };
        let contact = target.find(&frames)?;
        (contact.offset == 0).then_some(target)
    }
    pub fn slope(self) -> f32 {
        self.entry.normal[2].clamp(-1., 1.).acos().to_degrees()
    }
    // Look for exactly one off→on transition near the intended sample. Reject
    // dissimilar posture, geometry or event history. Never prune on a missing match.
    pub fn find(self, frames: &[Sample]) -> Option<Match> {
        let frames = frames.get(..SPAN)?;
        let n = self.entry.normal;
        if !valid(n)
            || frames
                .iter()
                .any(|s| s.p.teleports != self.entry.p.teleports)
        {
            return None;
        }
        let mut found = None;
        for i in LEAD - TOL..=LEAD + TOL {
            let s = frames[i];
            if frames[i - 1].p.boarding != 0
                || s.p.boarding == 0
                || s.p.ducked != self.entry.p.ducked
                || !valid(s.normal)
                || dot(n, s.normal) < 0.985
            {
                continue;
            }
            let delta = diff(s.p.pos, self.entry.p.pos);
            let miss = length(delta);
            if !miss.is_finite() || miss > RADIUS || dot(n, delta).abs() > 8. {
                continue;
            }
            if found.is_some() {
                return None;
            }
            let offset = i as isize - LEAD as isize;
            let tail = frames[SPAN - 1].p;
            let exit_error = diff(tail.pos, self.exit.p.pos);
            let exit_miss = length(exit_error);
            let dv = length(diff(tail.vel, self.exit.p.vel));
            let lead = dot(exit_error, self.exit.p.vel) / length(self.exit.p.vel).max(1.);
            let lateral = (exit_miss * exit_miss - lead * lead).max(0.).sqrt();
            // Two fixed rankings: recover the local line, or buy some progress
            // while controlling transverse error and velocity mismatch.
            let score = miss + 3. * offset.unsigned_abs() as f32 + exit_miss + 0.08 * dv;
            let attack = lateral + 0.2 * miss + 0.04 * dv
                - lead
                - 0.05 * (tail.speed() - self.exit.p.speed());
            if !score.is_finite() || !attack.is_finite() {
                return None;
            }
            found = Some(Match {
                offset,
                miss,
                score,
                attack,
            });
        }
        found
    }
}
pub fn approaches(rides: &[Ride], zero: usize, end: usize) -> Vec<usize> {
    rides
        .iter()
        .filter_map(|r| r.board.checked_sub(LEAD))
        .filter(|&k| k > zero + SPAN && k + SPAN < end)
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use wosnext::simulation::Player;
    fn fixture() -> (Target, Vec<Sample>) {
        let off = Sample {
            p: Player::default(),
            normal: [0.; 3],
        };
        let on = Sample {
            p: Player {
                boarding: 1,
                ..Player::default()
            },
            normal: [0.8, 0., 0.6],
        };
        let mut frames = vec![off; SPAN];
        frames[LEAD..].fill(on);
        (
            Target {
                entry: on,
                exit: on,
            },
            frames,
        )
    }
    #[test]
    fn rejects_ambiguous_or_cross_event_and_short() {
        let (t, mut f) = fixture();
        assert_eq!(t.find(&f).unwrap().offset, 0);
        assert!(t.find(&f[..SPAN - 1]).is_none());
        f[2].p.teleports = 1;
        assert!(t.find(&f).is_none());
        f[2].p.teleports = 0;
        f[LEAD + 1] = f[0];
        assert!(t.find(&f).is_none());
    }
    #[test]
    fn wrong_surface_and_stance() {
        let (t, f) = fixture();
        for n in [
            [0.; 3],
            [-0.8, 0., 0.6],
            [0.8, 0., -0.6],
            [f32::NAN, 0., 0.6],
        ] {
            let mut v = f.clone();
            v[LEAD].normal = n;
            assert!(t.find(&v).is_none());
        }
        for pos in [[0., 97., 0.], [15., 0., 0.]] {
            let mut v = f.clone();
            v[LEAD].p.pos = pos;
            assert!(t.find(&v).is_none());
        }
        let mut v = f;
        v[LEAD].p.ducked = 1;
        assert!(t.find(&v).is_none());
    }
    #[test]
    fn late_and_early_contacts_are_not_zero() {
        let (t, f) = fixture();
        for delta in -5isize..=5 {
            let mut v = f.clone();
            let k = LEAD.checked_add_signed(delta).unwrap();
            v[..k].fill(f[0]);
            v[k..].fill(f[LEAD]);
            assert_eq!(
                t.find(&v).map(|h| h.offset),
                (delta.unsigned_abs() <= TOL).then_some(delta)
            );
        }
    }
}
