// SPDX-License-Identifier: GPL-2.0-or-later
//! A speculative hit never mutates the authoritative frame. Predict only our
//! own toss/serve or a clearly reachable incoming flight. A new flight ID,
//! denial or timeout always wins, including if a third rider got there first.
use super::*;
use surf_rooms::arena::sim::bomb_window;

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
fn ball(r: Rider, o: Object, age: f32) -> Option<Object> {
    let error = (250. * age - 450. * age * age + 6.).abs();
    if age < 0.25 || error > 29. {
        return None;
    }
    let speed = (1050. + 650. * (1. - error / 29.)) * if o.kind == Kind::Fire { 1.5 } else { 1. };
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
fn bomb(r: Rider, o: Object, age: f32) -> Option<Object> {
    let serve = o.state == Flight::Held;
    if o.target != r.id || age < 0.100 {
        return None;
    }
    let chest = add(r.pos, [0., 0., r.eye * 0.6]);
    if !serve {
        let d = sub(o.pos, chest);
        if length(d) > 115. || (dot(look(r.yaw, 0.), d) < 0. && length(d) > 60.) {
            return None;
        }
        let (early, late) = bomb_window(
            o.hits,
            o.hot,
            if o.state == Flight::Latched { 0.1 } else { 0. },
        );
        let remaining = if o.state == Flight::Latched {
            0.
        } else {
            (length(d) - 24.).max(0.) / length(sub(o.vel, r.vel)).max(1.)
        };
        if age + remaining < late || age + remaining > early {
            return None;
        }
    }
    let power = (800. * 1.2_f32.powi((o.hits as i32 + (!serve) as i32).min(8))).min(3200.);
    let dir = look(r.yaw, r.pitch.clamp(-60., 50.));
    let pos = add(chest, scale(look(r.yaw, 0.), 30.));
    Some(Object {
        pos,
        vel: scale(dir, power + dot(r.vel, dir).max(0.)),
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
        g: &Game,
        s: &mut Snapshot,
        r: Rider,
        gestures: &VecDeque<Gesture>,
    ) -> bool {
        let Some(a) = gestures.iter().find(|a| !a.toss) else {
            self.shot = None;
            return false;
        };
        let age = s.now_ms.saturating_sub(a.at);
        if age > 700 || !r.alive || r.dizzy_until > s.now_ms {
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
                    bomb(r, o, age as f32 * 0.001)
                } else if age >= 180
                    && o.owner == r.id
                    && o.state == Flight::Toss
                    && o.since_ms < a.at
                {
                    ball(r, o, (a.at - o.since_ms + 180) as f32 * 0.001)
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
        if let Some((point, _)) = g.scenery().and_then(|m| m.visual_contact(shot.pos, end)) {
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
        assert!(bomb(r, b, 0.05).is_none());
        assert!(bomb(r, b, 0.12).is_some());
        assert!(bomb(r, Object { target: 4, ..b }, 0.12).is_none());
    }
}
