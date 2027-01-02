// SPDX-License-Identifier: GPL-2.0-or-later
//! A speculative hit never mutates the authoritative frame. Predict only our
//! own toss/serve or a clearly reachable incoming flight. A new flight ID,
//! denial or timeout always wins, including if a third rider got there first.
use super::*;
use crate::play::surf::Hulls;
use surf_rooms::arena::sim::{BOMB_REACH, bomb_ahead, bomb_side, bomb_swing, chest};

#[derive(Default)]
pub(super) struct Preview {
    seq: u32,
    start: u32,
    original: u32,
    shot: Option<Object>,
    sound: u32,
}
pub(super) fn look(yaw: f32, pitch: f32) -> V {
    let (s, c) = yaw.to_radians().sin_cos();
    let (a, b) = pitch.to_radians().sin_cos();
    [c * b, s * b, -a]
}
/// What the match goes by, as far as this screen knows it.
pub(super) struct Known<'a> {
    pub map: Option<&'a Hulls>,
    pub history: &'a VecDeque<Snapshot>,
    /// Yourself on the clock of the match, not where you are drawn: that is
    /// ahead by the time a command travels.
    pub then: Rider,
    /// The last two commands on their way: it turns you by those, one by one.
    pub sent: [Input; 2],
}
/// Say nothing about what is this close to the limits of the rules, in ms and
/// in degrees: the match decides, and its answer sounds a moment later.
const SURE: u32 = 15;
const TURN: f32 = 3.;
impl Known<'_> {
    fn open(&self, a: V, b: V) -> bool {
        self.map.is_none_or(|m| m.visual_contact(a, b).is_none())
    }
    /// When this flight of the bomb began.
    fn launched(&self, o: &Object) -> Option<u32> {
        if o.state == Flight::Flying {
            return Some(o.since_ms);
        }
        let old = |s: &Snapshot| s.objects.iter().find(|b| b.id == o.id).copied();
        let seen = self.history.iter().rev().map_while(old);
        seen.filter(|b| b.state == Flight::Flying)
            .map(|b| b.since_ms)
            .next()
    }
    /// From your chest to the bomb at a moment that was shown.
    fn way(&self, o: &Object, now: u32, t: u32) -> Option<V> {
        let way = |s: &Snapshot| {
            let b = s.objects.iter().find(|b| b.id == o.id)?;
            Some((s.now_ms, sub(b.pos, chest(*s.rider(self.then.id)?))))
        };
        let i = self.history.partition_point(|s| s.now_ms <= t);
        let next = self.history.get(i).and_then(way);
        let (to, b) = next.unwrap_or((now, sub(o.pos, chest(self.then))));
        let Some((from, a)) = i.checked_sub(1).and_then(|i| way(&self.history[i])) else {
            return Some(b);
        };
        let f = t.saturating_sub(from) as f32 / to.saturating_sub(from).max(1) as f32;
        Some(add(a, scale(sub(b, a), f.min(1.))))
    }
    /// Whether this click sends the bomb back, by the rules of the match
    /// (rooms/src/arena/sim/bomb.rs).
    fn returns(&self, o: &Object, a: &Gesture, now: u32) -> Option<()> {
        let age = now.checked_sub(a.at)?;
        let launched = self.launched(o)?;
        // Clicked at this flight, not at the one before it.
        if a.at < launched || o.owner == self.then.id && now < launched + 300 + SURE {
            return None;
        }
        let landed = o.state == Flight::Latched;
        let (first, last, late) = bomb_swing(o.hits, o.hot, if landed { 0.1 } else { 0. });
        if age < first + SURE || age + 2 * SURE > last {
            return None;
        }
        let from = chest(self.then);
        let d = sub(o.pos, from);
        if length(d) > BOMB_REACH - 5. || !landed && !self.open(from, o.pos) {
            return None;
        }
        let lands = if landed {
            i64::from(o.since_ms)
        } else {
            let closing = length(sub(o.vel, self.then.vel)).max(1.);
            i64::from(now) + (1000. * (length(d) - 40.).max(0.) / closing) as i64 - 15
        };
        if i64::from(a.at) + late > lands {
            return None;
        }
        // Once it sits on you it no longer comes from anywhere.
        let newest = if landed { o.since_ms } else { now };
        let front = |t: u32, yaw: f32, pitch: f32| {
            let side = bomb_side(t.min(newest), launched, |t| self.way(o, now, t));
            side.is_some_and(|d| {
                [-TURN, TURN]
                    .into_iter()
                    .all(|by| bomb_ahead(d, yaw + by, pitch))
            })
        };
        let turned = |i: &Input| front(i.seen_ms, i.yaw, i.pitch);
        (front(a.at, a.yaw, a.pitch) || self.sent.iter().all(turned)).then_some(())
    }
}
/// `age`: seconds from the throw to the bat.
fn ball(r: Rider, o: Object, age: f32) -> Option<Object> {
    let error = (250. * age - 450. * age * age + 6.).abs();
    if age < 0.25 || error > 29. {
        return None;
    }
    let speed = (1050. + 650. * (1. - error / 29.)) * surf_rooms::arena::sim::pace(o.kind);
    let dir = add(look(r.yaw, r.pitch.clamp(-45., 45.)), [0., 0., 0.06]);
    let pos = add(
        add(r.pos, [0., 0., r.eye]),
        scale(look(r.yaw, r.pitch), 22.),
    );
    Some(Object {
        vel: add(r.vel, scale(dir, speed / length(dir))),
        state: Flight::Flying,
        hot: true,
        pos,
        ..o
    })
}
fn bomb(known: &Known, r: Rider, o: Object, a: &Gesture, now: u32) -> Option<Object> {
    let serve = o.state == Flight::Held;
    // The bat is there at 100 ms.
    if o.target != r.id || now < a.at + 100 || serve && a.at > o.deadline_ms {
        return None;
    }
    if !serve {
        known.returns(&o, a, now)?;
    }
    let power = (800. * 1.2_f32.powi((o.hits as i32 + (!serve) as i32).min(8))).min(3200.);
    let dir = look(r.yaw, r.pitch.clamp(-60., 50.));
    let pos = if serve {
        add(add(chest(r), scale(look(r.yaw, 0.), 30.)), [0., 0., 2.])
    } else {
        o.pos
    };
    Some(Object {
        pos,
        vel: scale(dir, power + 0.3 * dot(r.vel, dir).max(0.)),
        owner: r.id,
        target: 0,
        state: Flight::Flying,
        hot: false,
        ..o
    })
}
impl Preview {
    pub(super) fn confirm(&mut self, r: Rider) -> bool {
        if self.sound == 0 || r.hit_ms.abs_diff(self.sound) > 650 {
            return false;
        }
        self.sound = 0;
        true
    }
    pub(super) fn show(
        &mut self,
        known: &Known,
        s: &mut Snapshot,
        r: Rider,
        gestures: &VecDeque<Gesture>,
    ) -> bool {
        let Some(a) = gestures.iter().find(|a| !a.toss) else {
            self.shot = None;
            return false;
        };
        let age = s.now_ms.saturating_sub(a.at);
        // After the round a swing is only for show.
        let over = s.phase == Phase::Result;
        if age > 700 || over || !r.alive || r.dizzy_until > s.now_ms {
            self.shot = None;
            return false;
        }
        if self.seq != a.seq {
            self.shot = None;
        }
        let mut fresh = false;
        if self.shot.is_none() && self.seq != a.seq && age <= 450 {
            let candidate = s.objects.iter().find_map(|&o| {
                if o.kind == Kind::Bomb {
                    bomb(known, r, o, a, s.now_ms)
                } else if age >= 180
                    && o.owner == r.id
                    && o.state == Flight::Toss
                    && o.since_ms < a.at
                {
                    // The match counts the commands between the two clicks.
                    let gap = gestures.iter().find(|t| t.toss && t.seq <= a.seq);
                    let gap = gap.map_or(a.at - o.since_ms, |t| (a.seq - t.seq) * STEP_MS);
                    ball(r, o, (gap + 180) as f32 * 0.001)
                } else {
                    None
                }
            });
            if let Some(shot) = candidate {
                self.original = shot.id;
                self.start = s.now_ms;
                self.sound = s.now_ms;
                self.seq = a.seq;
                self.shot = Some(shot);
                fresh = true;
            }
        }
        let Some(mut shot) = self.shot else {
            return false;
        };
        let elapsed = s.now_ms.saturating_sub(self.start);
        let Some(slot) = s.objects.iter_mut().find(|o| {
            o.id == self.original
                || (self.original == 0 && o.owner == r.id && o.state == Flight::Toss)
        }) else {
            self.shot = None;
            return false;
        };
        if elapsed > 420
            || (a.confirmed != 0 && s.now_ms > a.confirmed + 280 && r.hit_ms < a.confirmed)
        {
            self.shot = None;
            return false;
        }
        let t = elapsed as f32 * 0.001;
        let mut end = add(shot.pos, scale(shot.vel, t));
        if shot.kind != Kind::Bomb {
            end[2] -= 320. * t * t;
        }
        if let Some((point, _)) = known.map.and_then(|m| m.visual_contact(shot.pos, end)) {
            end = point;
        }
        shot.pos = end;
        shot.since_ms = self.start;
        *slot = shot;
        fresh
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contact_band_and_target_are_not_cosmetic() {
        let r = Rider {
            id: 3,
            alive: true,
            ..Default::default()
        };
        assert!(ball(r, Object::default(), 0.18).is_none());
        assert!(ball(r, Object::default(), 0.58).unwrap().vel[0] > 1600.);
        let b = Object {
            kind: Kind::Bomb,
            target: 3,
            state: Flight::Held,
            ..Default::default()
        };
        let b = Object {
            deadline_ms: 3000,
            ..b
        };
        let history = VecDeque::new();
        let known = Known {
            map: None,
            history: &history,
            then: r,
            sent: [Input::default(); 2],
        };
        let click = Gesture {
            at: 1000,
            ..Gesture::default()
        };
        assert!(bomb(&known, r, b, &click, 1050).is_none());
        assert!(bomb(&known, r, b, &click, 1120).is_some());
        assert!(bomb(&known, r, Object { target: 4, ..b }, &click, 1120).is_none());
    }
}
