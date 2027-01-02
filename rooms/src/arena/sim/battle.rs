// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

const POOL: usize = 192;
const G: f32 = 800. * 0.8;
const RADIUS: f32 = BALL;

/// How a hit ball goes after the one it was hit at.
struct Flyer {
    /// Times the speed of a baseball.
    speed: f32,
    /// How hard it curves towards them, units/s².
    pull: f32,
    /// How far off your aim may be: the tangent of the angle.
    wide: f32,
}
/// How fast a ball of this kind leaves the bat, times a baseball.
pub fn pace(kind: Kind) -> f32 {
    flyer(kind).speed
}
fn flyer(kind: Kind) -> Flyer {
    if kind == Kind::Fire {
        Flyer {
            speed: 1.3,
            pull: 3200.,
            wide: 0.5,
        }
    } else {
        Flyer {
            speed: 1.,
            pull: 1400.,
            wide: 0.4,
        }
    }
}

#[derive(Default)]
pub(super) struct Ball {
    pub obj: Object,
    toss_seq: u32,
    lag: u32,
    hit_swing: u32,
    pickup_ms: u32,
    path: VecDeque<(u32, V)>,
    // Facing impact: hold the verdict, not an extra moving projectile.
    impact: Option<(u32, u32, V)>,
}
impl Ball {
    pub(super) fn pending(&self) -> bool {
        self.impact.is_some()
    }
    fn record(&mut self, now: u32) {
        if self.path.len() == HISTORY {
            self.path.pop_front();
        }
        self.path.push_back((now, self.obj.pos));
    }
}

fn tossed(r: Rider, t: f32) -> V {
    let offset = add(mul(look(r.yaw, 0.), 20.), mul(look(r.yaw + 90., 0.), 3.));
    add(add(chest(r), offset), up(250. * t - 450. * t * t))
}
fn floor(world: &impl World, o: V) -> Option<V> {
    for lift in [8., 24.] {
        let a = add(o, up(lift));
        let b = sub(o, up(2048.));
        if let Some((f, n)) = world.trace(a, b, RADIUS)
            && f > 0.
            && n[2] > 0.1
        {
            return Some(lerp(a, b, f));
        }
    }
    None
}
fn landing(world: &impl World, origin: V, mut v: V) -> Option<(V, u32)> {
    let mut a = add(origin, up(8.));
    for n in 1..=60 {
        v[2] -= 40.;
        let b = add(a, mul(v, 0.05));
        if let Some((f, normal)) = world.trace(a, b, RADIUS) {
            a = add(lerp(a, b, f), mul(normal, 0.1));
            if normal[2] > 0.7 {
                return Some((a, (n * 50).min(2000)));
            }
            v = mul(sub(v, mul(normal, dot(v, normal))), 0.8);
        } else {
            a = b;
        }
    }
    None
}
fn faces(r: Rider, v: V) -> bool {
    dot(look(r.yaw, 0.), unit(flat(v))) <= -0.3
}
fn parry(r: Rider, now: u32, v: V) -> bool {
    r.swing_ms != 0 && (60..=300).contains(&(now - r.swing_ms)) && faces(r, v)
}

// Perpendicular error at closest approach including the ballistic drop.
fn miss(b: Object, r: Rider) -> Option<(V, f32, f32)> {
    let d = sub(centre(r), b.pos);
    let v = sub(r.vel, b.vel);
    let t = -dot(d, v) / dot(v, v).max(1.);
    if !(0.01..=3.).contains(&t) {
        return None;
    }
    let e = add(add(d, mul(v, t)), up(G * t * t * 0.5));
    Some((e, t, len(e) / (len(v) * t)))
}

impl Match {
    pub(super) fn ball(&mut self, kind: Kind, state: Flight, pos: V, vel: V) -> Option<&mut Ball> {
        if self.balls.len() >= POOL {
            return None;
        }
        let obj = Object {
            id: self.key(),
            kind,
            state,
            pos,
            vel,
            since_ms: self.s.now_ms,
            ..Object::default()
        };
        self.balls.push(Ball {
            obj,
            ..Ball::default()
        });
        self.balls.last_mut()
    }
    pub(super) fn stock(&mut self, world: &impl World) {
        let mut spots = world.pickups();
        if spots.is_empty() {
            for n in 0..6 {
                let r = self.s.riders[n % self.s.riders.len()];
                spots.push((Kind::Ball, add(r.pos, mul(look(n as f32 * 60., 0.), 84.))));
            }
        }
        for (kind, at) in spots {
            if kind != Kind::Bomb {
                self.ball(kind, Flight::Rest, floor(world, at).unwrap_or(at), [0.; 3]);
            }
        }
    }
    pub(super) fn disown(&mut self, id: u32) {
        for b in &mut self.balls {
            if b.obj.owner == id {
                b.obj.owner = 0;
                b.obj.hot = false;
                b.obj.target = 0;
                b.impact = None;
            }
        }
    }
    pub(super) fn drop_weapon(&mut self, world: &impl World, i: usize, impulse: Option<V>) {
        let r = self.s.riders[i];
        let (kind, project) = match r.weapon {
            Weapon::Lance => (Kind::Lance, None),
            Weapon::Stick => (Kind::Stick, None),
            Weapon::Bat if self.s.mode == Mode::Bomb && impulse.is_some() => (Kind::Stick, impulse),
            _ => return,
        };
        let (o, delay) = project
            .and_then(|v| landing(world, r.pos, v))
            .unwrap_or_else(|| (floor(world, r.pos).unwrap_or(self.players[i].safe), 0));
        if let Some(b) = self.ball(kind, Flight::Rest, o, [0.; 3]) {
            b.pickup_ms = b.obj.since_ms + delay;
        }
    }
    pub(super) fn toss(&mut self, r: Rider, seq: u32) -> bool {
        let kind = if r.fires > 0 { Kind::Fire } else { Kind::Ball };
        let Some(b) = self.ball(kind, Flight::Toss, tossed(r, 0.), [0.; 3]) else {
            return false;
        };
        b.obj.owner = r.id;
        b.toss_seq = seq;
        true
    }
    fn collect(&mut self, world: &impl World, b: Object) -> bool {
        let now = self.s.now_ms;
        if now < b.since_ms + 500 {
            return false;
        }
        for i in 0..self.players.len() {
            let r = self.s.riders[i];
            if !r.alive || r.dizzy_until > now || r.weapon == Weapon::Lance {
                continue;
            }
            if matches!(b.kind, Kind::Ball) && r.balls >= CAP
                || b.kind == Kind::Fire && r.fires >= CAP
                || b.kind == Kind::Stick && r.weapon != Weapon::Bat
            {
                continue;
            }
            let d = sub(r.pos, b.pos);
            let [lo, hi] = pickup(b.kind);
            if (0..2).any(|n| d[n] + 16. < lo[n] || d[n] - 16. > hi[n])
                || d[2] > hi[2]
                || d[2] + height(r) < lo[2]
            {
                continue;
            }
            if !clear(world, b.pos, add(r.pos, up(20.))) {
                continue;
            }
            match b.kind {
                Kind::Ball => self.s.riders[i].balls += 1,
                Kind::Fire => {
                    self.s.riders[i].balls = (r.balls + 1).min(CAP);
                    self.s.riders[i].fires += 1;
                }
                Kind::Stick => self.s.riders[i].weapon = Weapon::Stick,
                Kind::Lance => {
                    self.drop_weapon(world, i, None);
                    for n in 0..r.balls {
                        let yaw = r.yaw + 60. + 360. * n as f32 / r.balls as f32;
                        let v = add(add(mul(look(yaw, 0.), 110.), up(140.)), mul(r.vel, 0.5));
                        let kind = if n < r.fires { Kind::Fire } else { Kind::Ball };
                        self.ball(kind, Flight::Flying, add(r.pos, up(8.)), v);
                    }
                    let p = &mut self.s.riders[i];
                    p.weapon = Weapon::Lance;
                    p.balls = 0;
                    p.fires = 0;
                    p.toss_ms = 0;
                }
                _ => continue,
            }
            self.s.riders[i].pickup_ms = now;
            return true;
        }
        false
    }
    fn target(&self, b: Object, r: Rider, lag: u32) -> Option<Rider> {
        let j = self.index(b.target)?;
        let t = self.s.riders[j];
        if !t.alive || t.id == r.id || !self.s.ffa && t.team == r.team {
            return None;
        }
        self.players[j].at(self.s.now_ms.saturating_sub(lag))
    }
    fn strike(&mut self, world: &impl World, b: &mut Ball, i: usize, at: V, speed: Option<f32>) {
        let now = self.s.now_ms;
        let r = self.s.riders[i];
        let returning = b.obj.hot && b.obj.owner != r.id;
        let low = speed.is_none() && (b.obj.state == Flight::Rest || at[2] < chest(r)[2] - 24.);
        let flyer = flyer(b.obj.kind);
        let mut power = speed.unwrap_or(if low { 1000. } else { 1300. }) * flyer.speed;
        if returning {
            power = power.max(1.2 * len(b.impact.map_or(b.obj.vel, |(_, _, v)| v)));
        }
        let dir = if low {
            add(look(r.yaw, 0.), up(0.45))
        } else {
            add(look(r.yaw, r.pitch.clamp(-45., 45.)), up(0.06))
        };
        self.s.riders[i].hit_ms = now;
        b.obj = Object {
            id: self.key(),
            state: Flight::Flying,
            kind: b.obj.kind,
            hot: true,
            owner: r.id,
            hits: if returning {
                b.obj.hits.saturating_add(1)
            } else {
                0
            },
            pos: at,
            vel: add(r.vel, mul(unit(dir), power.min(6000.))),
            since_ms: now,
            deadline_ms: now + 4000,
            target: 0,
        };
        b.lag = r.swing_ms.saturating_sub(self.players[i].swing.view);
        b.hit_swing = r.swing_ms;
        b.impact = None;
        b.path.clear();
        b.path.reserve(HISTORY);
        b.record(now);
        let mut best = flyer.wide;
        for (j, t) in self.s.riders.iter().enumerate() {
            if !t.alive || t.id == r.id || !self.s.ffa && t.team == r.team {
                continue;
            }
            let Some(t) = self.players[j].at(now.saturating_sub(b.lag)) else {
                continue;
            };
            if len(sub(centre(t), at)) < 3500.
                && let Some((_, _, error)) = miss(b.obj, t)
                && error < best
                && clear(world, at, centre(t))
            {
                best = error;
                b.obj.target = t.id;
            }
        }
    }
    fn toss_step(&mut self, world: &impl World, b: &mut Ball) {
        let now = self.s.now_ms;
        let mut vel = [0.; 3];
        if let Some(i) = self.index(b.obj.owner) {
            let r = self.s.riders[i];
            vel = mul(r.vel, 0.5);
            if r.alive && r.toss_ms == b.obj.since_ms && !self.players[i].warped {
                if r.toss_ms == now {
                    // The off-hand itself may be on the far side of a wall.
                    b.obj.pos = chest(r);
                }
                let gap = self.players[i].swing.seq.saturating_sub(b.toss_seq);
                if r.swing_ms != 0 && now - r.swing_ms == 180 && r.swing_side == 1 && gap < 60 {
                    let age = (gap * STEP_MS + 180) as f32 * 0.001;
                    let error = (250. * age - 450. * age * age + 6.).abs();
                    if age >= 0.25 && error <= 29. {
                        let at = tossed(r, age);
                        if clear(world, chest(r), at) {
                            self.s.riders[i].toss_ms = 0;
                            self.strike(world, b, i, at, Some(1050. + 650. * (1. - error / 29.)));
                            return;
                        }
                    }
                }
                let age = (now - r.toss_ms) as f32 * 0.001;
                let at = tossed(r, age);
                if let Some((f, _)) = world.trace(b.obj.pos, at, RADIUS) {
                    b.obj.pos = lerp(b.obj.pos, at, f);
                } else if age < 0.9 {
                    b.obj.pos = at;
                    return;
                }
                self.s.riders[i].toss_ms = 0;
                vel = add(r.vel, up(250. - 900. * age));
            } else if self.players[i].warped {
                self.s.riders[i].toss_ms = 0;
                vel = [0.; 3];
            }
        }
        b.obj.state = Flight::Flying;
        b.obj.vel = vel;
        b.obj.since_ms = now;
        b.record(now);
    }

    // The barrel, unlike the player hit zone, sweeps through a narrow arc.
    fn bat(&mut self, world: &impl World, b: &mut Ball) -> bool {
        let now = self.s.now_ms;
        for i in 0..self.players.len() {
            let r = self.s.riders[i];
            let p = &self.players[i];
            let age = now - r.swing_ms;
            if !r.alive
                || r.swing_ms == 0
                || !(110..265).contains(&age)
                || r.swing_ms == b.hit_swing && r.id == b.obj.owner
            {
                continue;
            }
            if b.impact.is_some_and(|(id, _, _)| id != r.id) {
                continue;
            }
            if b.obj.state == Flight::Rest && len(sub(b.obj.pos, r.pos)) > 240. {
                continue;
            }
            for t in (age - STEP_MS).max(110)..=age.min(250) {
                let at = if b.obj.state == Flight::Rest {
                    b.obj.pos
                } else {
                    let view = p.swing.view + t;
                    if view < b.obj.since_ms {
                        continue;
                    }
                    let Some(at) = sample(&b.path, view, lerp) else {
                        continue;
                    };
                    at
                };
                let a = p.at(r.swing_ms + t).unwrap_or(r);
                let [hand, tip] = shaft(a, p.swing.weapon, r.swing_side, t);
                let way = unit(sub(tip, hand));
                let k = dot(sub(at, hand), way).clamp(0., len(sub(tip, hand)));
                if len(sub(at, add(hand, mul(way, k)))) <= NEAR && clear(world, chest(a), at) {
                    let pos = if b.obj.state == Flight::Rest {
                        add(at, up(2.))
                    } else {
                        at
                    };
                    self.strike(world, b, i, pos, None);
                    return true;
                }
            }
        }
        false
    }

    fn hit_body(&self, b: &Ball, end: V, start_f: f32, end_f: f32) -> Option<(usize, f32)> {
        let now = self.s.now_ms.saturating_sub(b.lag);
        let owner = self.s.rider(b.obj.owner)?;
        let mut first = None;
        for (i, t) in self.s.riders.iter().enumerate() {
            if !t.alive
                || t.id == owner.id
                || !self.s.ffa && t.team == owner.team
                || t.dizzy_until > self.s.now_ms
            {
                continue;
            }
            let Some(to) = self.players[i].at(now) else {
                continue;
            };
            let from = self.players[i]
                .at(now.saturating_sub(STEP_MS))
                .unwrap_or(to);
            if let Some(f) = body(
                b.obj.pos,
                end,
                pose(from, to, start_f),
                pose(from, to, end_f),
                RADIUS,
            ) && first.is_none_or(|(_, best)| f < best)
            {
                first = Some((i, f));
            }
        }
        first
    }
    fn impact(&mut self, b: &mut Ball, i: Option<usize>, v: V) {
        if let Some(i) = i
            && self.dizzy(i, v)
            && self.s.phase == Phase::Live
            && let Some(by) = self.index(b.obj.owner)
        {
            let r = &mut self.s.riders[by];
            r.hits = r.hits.saturating_add(1);
        }
        b.obj.vel = add(mul(v, -0.18), up(140.));
        b.obj.hot = false;
        b.obj.target = 0;
        b.impact = None;
        b.obj.deadline_ms = 0;
    }
    fn fly(&mut self, world: &impl World, b: &mut Ball) {
        let now = self.s.now_ms;
        if b.obj.hot && now >= b.obj.deadline_ms {
            b.obj.hot = false;
            b.obj.target = 0;
        }
        let mut v = b.obj.vel;
        if let Some(&r) = self.s.rider(b.obj.owner)
            && let Some(t) = self.target(b.obj, r, b.lag)
            && let Some((e, time, _)) = miss(b.obj, t)
        {
            let pull = flyer(b.obj.kind).pull;
            v = add(v, mul(cap(mul(e, 2. / (time * time)), pull), DT));
        }
        v[2] -= G * DT;
        let mut start = 0.;
        for _ in 0..3 {
            let end = add(b.obj.pos, mul(v, DT * (1. - start)));
            let wall = world.trace(b.obj.pos, end, RADIUS);
            let f = wall.map_or(1., |(f, _)| f);
            let stop = lerp(b.obj.pos, end, f);
            let finish = start + (1. - start) * f;
            if b.obj.hot
                && self.play
                && let Some((i, t)) = self.hit_body(b, stop, start, finish)
            {
                let r = self.s.riders[i];
                b.obj.pos = lerp(b.obj.pos, stop, t);
                if parry(r, now, v) {
                    self.strike(world, b, i, b.obj.pos, None);
                } else if faces(r, v) {
                    b.impact = Some((r.id, now + (self.players[i].rtt + 30).min(300), v));
                    b.obj.vel = [0.; 3];
                    b.record(now);
                } else {
                    self.impact(b, Some(i), v);
                    b.record(now);
                }
                return;
            }
            b.obj.pos = stop;
            let Some((_, normal)) = wall else {
                break;
            };
            b.obj.target = 0;
            v = mul(sub(v, mul(normal, 1.55 * dot(v, normal))), 0.86);
            b.obj.pos = add(stop, mul(normal, 0.05));
            if normal[2] > 0.7 && len(v) < 70. {
                b.obj = Object {
                    id: b.obj.id,
                    kind: b.obj.kind,
                    pos: b.obj.pos,
                    since_ms: now,
                    ..Object::default()
                };
                b.path.clear();
                return;
            }
            start = finish;
        }
        b.obj.vel = v;
        if len(v) < 300. {
            b.obj.hot = false;
            b.obj.target = 0;
            b.obj.deadline_ms = 0;
        }
        b.record(now);
    }
    fn ball_step(&mut self, world: &impl World, b: &mut Ball) -> bool {
        let now = self.s.now_ms;
        if let Some((id, until, v)) = b.impact {
            let i = self.index(id).filter(|&i| self.s.riders[i].alive);
            if let Some(i) = i
                && parry(self.s.riders[i], now, v)
            {
                self.strike(world, b, i, b.obj.pos, None);
            } else if i.is_none() || now >= until {
                self.impact(b, i, v);
                b.record(now);
            } else if !self.bat(world, b) {
                b.record(now);
            }
            return true;
        }
        if b.obj.state == Flight::Toss {
            self.toss_step(world, b);
            return true;
        }
        if matches!(b.obj.kind, Kind::Ball | Kind::Fire) && self.bat(world, b) {
            return true;
        }
        if b.obj.state == Flight::Rest {
            return now < b.pickup_ms || !self.collect(world, b.obj);
        }
        self.fly(world, b);
        now < b.obj.since_ms + 12000
    }
    /// Balls in every mode, and the sticks that lie about.
    pub(super) fn battle(&mut self, world: &impl World) {
        // Taking a lance can append scatter balls. Step only the original set.
        for k in (0..self.balls.len()).rev() {
            let mut b = std::mem::take(&mut self.balls[k]);
            if self.ball_step(world, &mut b) {
                self.balls[k] = b;
            } else {
                self.balls.swap_remove(k);
            }
        }
    }
}
