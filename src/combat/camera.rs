// SPDX-License-Identifier: GPL-2.0-or-later
//! The cameras that leave a rider's eyes: your own fall, the replay of a
//! knockout and the dizzy spell. Timings are those of the last game.
use super::{fall::Body, flight::look, *};
use crate::play::surf::Hulls;

/// The last two seconds, then out to the body, then its flight.
pub(super) const LEAD: u32 = 2000;
const TAIL: u32 = 2700;
const LINGER: u32 = 100;
const OUT: f32 = 400.;
/// Your own body first, so that the cut to another rider explains itself.
pub(super) const FALL: u32 = 700;

pub(super) fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn bend(a: f32, b: f32, f: f32) -> f32 {
    a + ((b - a + 180.).rem_euclid(360.) - 180.) * f
}
fn level(pitch: f32) -> f32 {
    (pitch + 180.).rem_euclid(360.) - 180.
}
fn room(map: Option<&Hulls>, from: V, to: V) -> f32 {
    map.map_or(1., |m| m.camera_reach(from, to))
}

#[derive(Clone, Copy, Default)]
pub(super) struct Shot {
    pub eye: V,
    pub pitch: f32,
    pub yaw: f32,
}
impl Shot {
    pub fn of(r: &Rider) -> Self {
        Self {
            eye: add(r.pos, [0., 0., r.eye]),
            pitch: r.pitch,
            yaw: r.yaw,
        }
    }
    pub fn from(view: &View) -> Self {
        Self {
            eye: view.eye,
            pitch: view.pitch,
            yaw: view.yaw,
        }
    }
    pub fn apply(self, view: &mut View) {
        view.eye = self.eye;
        view.pitch = self.pitch;
        view.yaw = self.yaw;
    }
    fn toward(self, to: Self, f: f32) -> Self {
        Self {
            eye: add(self.eye, scale(sub(to.eye, self.eye), f)),
            pitch: bend(self.pitch, to.pitch, f),
            yaw: bend(self.yaw, to.yaw, f),
        }
    }
}

/// Behind and above a point, never through a wall.
fn orbit(map: Option<&Hulls>, pivot: V, pitch: f32, yaw: f32, reach: f32) -> Shot {
    let end = add(pivot, scale(look(yaw, pitch), -reach));
    let free = room(map, pivot, end);
    Shot {
        eye: add(pivot, scale(sub(end, pivot), (free - 0.04).max(0.))),
        pitch,
        yaw,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Replay {
    pub start: Instant,
    /// How long the live picture stays before the recording starts.
    pub hold: u32,
    pub ko: u32,
    pub victim: u32,
    pub killer: u32,
    pub last: Shot,
    left: Option<(f64, Shot, f32)>,
    chase: Option<Chase>,
    /// How fast that was moving as the picture left it.
    glide: V,
    /// Last moment shown from outside, and how far it looks down.
    high: (f64, f32),
}
/// Behind the bomb on its way. It hangs on a spring: it falls back as the bomb
/// gets faster and rolls up to it when it hits, never stops with it.
#[derive(Clone, Copy)]
struct Chase {
    at: f64,
    bomb: u32,
    /// Where the bomb was drawn last, and what trails behind it.
    lead: V,
    pos: V,
    course: V,
    /// Share of the room behind it that is free.
    room: f32,
    /// 1: looking at whom it hits, not along its way.
    near: f32,
}
impl Chase {
    const LAG: f32 = 0.075;
    const FAR: f32 = 120.;
    const BACK: f32 = 62.;
    fn new(at: f64, o: &Object, way: V) -> Self {
        let lag = (length(o.vel) * Self::LAG).min(Self::FAR);
        Self {
            at,
            bomb: o.id,
            lead: o.pos,
            pos: add(o.pos, scale(way, -lag)),
            course: way,
            room: 1.,
            near: 0.,
        }
    }
    fn step(&mut self, map: Option<&Hulls>, at: f64, o: Option<&Object>, victim: Option<&Rider>) {
        let dt = (at - self.at).clamp(0., 100.) as f32 * 0.001;
        let first = self.at == at;
        self.at = at;
        let part = |time: f32| 1. - (-dt / time).exp();
        let chest = victim.map(|v| add(v.pos, [0., 0., 42.]));
        let to = o.map_or(self.lead, |o| o.pos);
        if dt > 0. {
            // Exactly what follows a point that moves evenly in between.
            let (k, w) = (dt / Self::LAG, part(Self::LAG));
            let gone = sub(to, self.lead);
            let behind = add(scale(sub(self.lead, self.pos), 1. - w), scale(gone, w / k));
            let far = length(behind);
            self.pos = sub(to, scale(behind, Self::FAR.min(far) / far.max(0.001)));
        }
        self.lead = to;
        let d = chest.map(|c| sub(c, to));
        let left = d.map_or(0., length);
        if let Some(o) = o.filter(|o| o.state == Flight::Flying)
            && left > 130.
        {
            let way = add(unit(o.vel), d.map_or([0.; 3], |d| scale(unit(d), 1.3)));
            self.course = unit(add(
                self.course,
                scale(sub(unit(way), self.course), part(0.16)),
            ));
        }
        let near = smooth((520. - left) / 400.);
        self.near += (near - self.near) * if first { 1. } else { part(0.12) };
        let free = room(map, to, self.eye(1.));
        let time = if free < self.room { 0.03 } else { 0.3 };
        self.room += (free - self.room) * if first { 1. } else { part(time) };
    }
    fn eye(&self, room: f32) -> V {
        let from = add(
            self.pos,
            add(scale(self.course, -Self::BACK), [0., 0., 27.]),
        );
        add(
            self.lead,
            scale(sub(from, self.lead), (room - 0.04).max(0.)),
        )
    }
    fn shot(&self) -> Shot {
        let eye = self.eye(self.room);
        // Over the bomb along its way; at the end at what it is stuck to.
        let along = add(self.pos, scale(self.course, 260.));
        let on = add(self.pos, scale(self.course, 40.));
        let aim = sub(add(along, scale(sub(on, along), self.near)), eye);
        Shot {
            eye,
            pitch: -aim[2].atan2(aim[0].hypot(aim[1])).to_degrees(),
            yaw: aim[1].atan2(aim[0]).to_degrees(),
        }
    }
}
fn unit(v: V) -> V {
    scale(v, 1. / length(v).max(0.001))
}
/// What the camera is doing at this moment.
pub(super) enum Stage {
    Live(f64),
    /// Match time to show. Not whole milliseconds: at 300 pictures a second
    /// those are 3, 3 and then 4 of them, and that is seen.
    Eyes(f64),
    Outside(f64),
    Over,
}
impl Replay {
    pub fn new(start: Instant, hold: u32, victim: &Rider, from: Shot) -> Self {
        Self {
            start,
            hold,
            ko: victim.ko_ms,
            victim: victim.id,
            killer: victim.killer,
            last: from,
            left: None,
            chase: None,
            glide: [0.; 3],
            high: (0., 25.),
        }
    }
    /// Match time to show, and from where.
    pub fn stage(&self, now: Instant) -> Stage {
        let t = now.saturating_duration_since(self.start).as_secs_f64() * 1000.;
        let hold = f64::from(self.hold);
        if t < hold {
            return Stage::Live(t);
        }
        let t = t - hold;
        let at = (f64::from(self.ko) + t - f64::from(LEAD)).max(0.);
        if t < f64::from(LEAD + LINGER) {
            Stage::Eyes(at)
        } else if t < f64::from(LEAD + TAIL) {
            Stage::Outside(at)
        } else {
            Stage::Over
        }
    }
    /// Your own body leaves your head, from where you last saw yourself.
    pub fn fall(&self, map: Option<&Hulls>, t: f64, body: Option<&Body>) -> Shot {
        let Some(body) = body else { return self.last };
        let pivot = add(body.hips, [0., 0., 14.]);
        let out = smooth(t as f32 / OUT);
        let to = orbit(map, pivot, 18., self.last.yaw, 24. + 106. * out);
        self.last.toward(to, out)
    }
    /// Through the hitter's eyes, or over the bomb that is on its way.
    /// Returns whose eyes these are, 0 from outside.
    pub fn eyes(
        &mut self,
        map: Option<&Hulls>,
        s: &Snapshot,
        avoid: u32,
        at: f64,
    ) -> Option<(Shot, u32)> {
        let bomb = s
            .objects
            .iter()
            .find(|o| o.kind == Kind::Bomb && matches!(o.state, Flight::Flying | Flight::Latched));
        if bomb.is_some() || self.chase.is_some() {
            let victim = s.rider(self.victim);
            if let Some(o) = bomb.filter(|o| self.chase.is_none_or(|c| c.bomb != o.id)) {
                // A return is a cut, not a swing over the top of the bomb.
                let to = victim.map_or(o.vel, |v| sub(add(v.pos, [0., 0., 42.]), o.pos));
                let way = if length(o.vel) > 1. { o.vel } else { to };
                let way = add(unit(way), scale(unit(to), 1.3));
                self.chase = Some(Chase::new(at, o, unit(way)));
            }
            // Gone off: stay with the one it hit, not with who sent it.
            let chase = self.chase.as_mut()?;
            let dt = (at - chase.at) as f32 * 0.001;
            chase.step(map, at, bomb, victim);
            let shot = chase.shot();
            let gone = sub(shot.eye, self.last.eye);
            self.glide = scale(gone, if dt > 0.0001 { 1. / dt } else { 0. });
            if length(self.glide) > 4000. {
                self.glide = [0.; 3];
            }
            self.last = shot;
            return Some((self.last, 0));
        }
        // If you were the one who hit them, see it from their side.
        let pov = [self.killer, self.victim]
            .into_iter()
            .filter(|&id| id != 0 && id != avoid)
            .find_map(|id| s.rider(id).filter(|r| r.alive))?;
        self.last = Shot::of(pov);
        Some((self.last, pov.id))
    }
    pub fn outside(&mut self, map: Option<&Hulls>, at: f64, body: Option<&Body>) -> Shot {
        let Some(body) = body else {
            return self.left.map_or(self.last, |(_, from, _)| from);
        };
        let lift = |p: V| add(p, [0., 0., 12.]);
        let (since, from, side) = *self.left.get_or_insert_with(|| {
            // Keep looking the same way if there is room for it, now and at
            // the end of the slow turn around the body.
            let yaw = self.last.yaw;
            let room = |turn: f32| {
                [(body.hips, 0.), (body.rest, 0.), (body.rest, 62.)]
                    .map(|(p, more)| {
                        let shot = orbit(map, lift(p), 25., yaw + turn + more, 130.);
                        length(sub(shot.eye, lift(p)))
                    })
                    .into_iter()
                    .fold(f32::MAX, f32::min)
            };
            let mut best = (room(0.), 0.);
            for turn in [-45., 45., -90., 90., -135., 135., 180.] {
                let free = room(turn);
                if best.0 < 110. && free > best.0 + 15. {
                    best = (free, turn);
                }
            }
            let since = self.chase.map_or(at, |c| c.at);
            (since, self.last, yaw + best.1)
        });
        let t = (at - since).max(0.) as f32;
        let pivot = lift(body.hips);
        // Look down from higher up where a wall is close on that side.
        let yaw = side + t * 0.024;
        let free = |pitch| length(sub(orbit(map, pivot, pitch, yaw, 130.).eye, pivot));
        let mut best = (free(25.), 25.);
        for pitch in [45., 65.] {
            let room = free(pitch);
            if room > best.0 + 20. {
                best = (room, pitch);
            }
        }
        let (last, pitch) = self.high;
        let dt = (at - last.max(since)).max(0.) as f32 * 0.001;
        let pitch = pitch + (best.1 - pitch) * (1. - 0.5_f32.powf(dt / 0.09));
        self.high = (at, pitch);
        let to = orbit(map, pivot, pitch, yaw, 130.);
        let on = add(from.eye, scale(self.glide, 0.1 * (1. - (-0.01 * t).exp())));
        let eye = if room(map, from.eye, on) < 1. {
            from.eye
        } else {
            on
        };
        Shot { eye, ..from }.toward(to, smooth(t / OUT))
    }
}

/// Dizzy: off quickly, settling behind and above the seated body, and back in
/// your eyes as you stand.
#[derive(Default)]
pub(super) struct Boom {
    who: u32,
    pub out: f32,
    reach: f32,
    lift: f32,
}
impl Boom {
    /// None while the camera is still inside the head.
    pub fn place(
        &mut self,
        map: Option<&Hulls>,
        who: u32,
        from: Shot,
        left: u32,
        dt: f32,
    ) -> Option<Shot> {
        if self.who != who {
            *self = Self {
                who,
                lift: 14.,
                ..Self::default()
            };
        }
        let dt = dt.min(0.1);
        let step = if left as f32 > OUT { dt } else { -dt } * 1000. / OUT;
        self.out = (self.out + step).clamp(0., 1.);
        if self.out <= 0. {
            self.reach = 0.;
            return None;
        }
        let pitch = level(from.pitch).clamp(-15., 40.);
        let back = |lift: f32| scale(look(from.yaw, pitch + lift), -135.);
        let free = |lift: f32| 135. * room(map, from.eye, add(from.eye, back(lift)));
        // A wall close behind: look from higher up instead.
        let mut lift = 14.;
        let low = free(lift);
        if low < if self.lift > 20. { 115. } else { 80. } {
            let high = 52_f32.min(78. - pitch);
            if free(high) > low + 15. {
                lift = high;
            }
        }
        self.lift += (lift - self.lift) * (1. - 0.5_f32.powf(dt / 0.06));
        let now = free(self.lift);
        if self.reach == 0. || now < self.reach {
            self.reach = now;
        } else {
            self.reach += (now - self.reach) * (1. - 0.5_f32.powf(dt / 0.2));
        }
        let k = (1. - (1. - self.out).powi(3)) * self.reach;
        (k >= 24.).then(|| Shot {
            eye: add(from.eye, scale(back(self.lift), k / 135.)),
            pitch: pitch + self.lift * self.out,
            yaw: from.yaw,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn victim() -> Rider {
        Rider {
            id: 2,
            killer: 1,
            ko_ms: 9000,
            ..Default::default()
        }
    }
    #[test]
    fn replay_shows_two_seconds_then_the_launch_then_ends() {
        let now = Instant::now();
        let r = Replay::new(now, FALL, &victim(), Shot::default());
        let at = |ms| r.stage(now + Duration::from_millis(ms));
        assert!(matches!(at(0), Stage::Live(0.)));
        assert!(matches!(at(699), Stage::Live(699.)));
        assert!(matches!(at(700), Stage::Eyes(7000.)));
        assert!(matches!(at(2700), Stage::Eyes(9000.)));
        assert!(matches!(at(2800), Stage::Outside(9100.)));
        assert!(matches!(at(5399), Stage::Outside(11_699.)));
        assert!(matches!(at(5400), Stage::Over));
    }
    #[test]
    fn replay_uses_the_hitter_then_the_bomb_and_never_your_own_hit() {
        let mut s = Snapshot {
            riders: vec![
                Rider {
                    id: 1,
                    alive: true,
                    eye: 64.,
                    yaw: 90.,
                    ..Default::default()
                },
                Rider {
                    id: 2,
                    alive: true,
                    eye: 64.,
                    pos: [300., 0., 0.],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut r = Replay::new(Instant::now(), 0, &victim(), Shot::default());
        assert_eq!(r.eyes(None, &s, 2, 8000.).unwrap().1, 1);
        assert_eq!(r.eyes(None, &s, 1, 8000.).unwrap().1, 2);
        s.objects.push(Object {
            kind: Kind::Bomb,
            state: Flight::Flying,
            vel: [900., 0., 0.],
            pos: [100., 0., 40.],
            ..Default::default()
        });
        let (shot, eyes) = r.eyes(None, &s, 2, 8900.).unwrap();
        assert_eq!(eyes, 0);
        // Behind and over it, looking at whom it is after.
        assert!(shot.eye[0] < 60. && shot.eye[2] > 50. && shot.yaw.abs() < 1. && shot.pitch > 0.);
        // No cut when it leaves for the body.
        let body = fall::Fall::new(
            &|_, _, _| None,
            |_| vec![],
            Rider {
                launch: [280., 0., 430.],
                ..victim()
            },
            false,
            0,
        )
        .at(9100., true);
        let out = r.outside(None, 8901., Some(&body));
        assert!(length(sub(out.eye, shot.eye)) < 1.);
        let out = r.outside(None, 9600., Some(&body));
        assert!((length(sub(out.eye, add(body.hips, [0., 0., 12.]))) - 130.).abs() < 7.);
    }
    #[test]
    fn dizzy_boom_goes_out_and_returns_within_the_spell() {
        let mut boom = Boom::default();
        let from = Shot {
            eye: [0., 0., 64.],
            ..Default::default()
        };
        assert!(boom.place(None, 1, from, 0, 0.016).is_none());
        let mut far = 0f32;
        for i in 0..188 {
            let left = 3000 - i * 16;
            if let Some(s) = boom.place(None, 1, from, left, 0.016) {
                far = far.max(length(sub(s.eye, from.eye)));
                assert!(s.eye[0] < 0. && s.eye[2] > 64.);
            }
        }
        assert!((far - 135.).abs() < 0.1);
        assert!(boom.place(None, 1, from, 0, 0.05).is_none());
    }
}
