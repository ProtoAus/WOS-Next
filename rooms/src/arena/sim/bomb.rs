// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

/// Seconds *before* arrival, inclusive. Only pass grace for the latched rider.
pub fn bomb_window(hits: u16, hot: bool, grace: f32) -> (f32, f32) {
    let k = 1. - hits.min(10) as f32 / 10.;
    let early = 0.23 + 0.15 * k;
    let late = 0.13 - (0.18 + grace) * k;
    if hot {
        let quarter = (early - late) * 0.25;
        (early - quarter, late + quarter)
    } else {
        (early, late)
    }
}

/// A bat meets the bomb this near to the chest it is swung from.
pub const BOMB_REACH: f32 = 115.;
/// The first and the last ms of a swing that can send it back, and how long
/// before it lands on you the press has to be (less than 0: after it).
pub fn bomb_swing(hits: u16, hot: bool, grace: f32) -> (u32, u32, i64) {
    let (early, late) = bomb_window(hits, hot, grace);
    let late = (late * 1000.).round() as i64;
    (late.max(50) as u32, (early * 1000.).round() as u32, late)
}
/// Which way it comes from, seen from the chest: where it was at `t`, or if
/// it was on top of you by then, a little further back on its way in.
/// Near the chest the bearing flips too quickly to go by. `way`: from the
/// chest to the bomb at a moment of this flight.
pub fn bomb_side(t: u32, launched: u32, way: impl Fn(u32) -> Option<V>) -> Option<V> {
    let mut t = t;
    let mut d = way(t)?;
    for _ in 0..25 {
        if len(d) >= 60. || t < launched + 10 {
            break;
        }
        t -= 10;
        d = way(t)?;
    }
    Some(d)
}
/// Anywhere in the half of the world in front of you will do.
pub fn bomb_ahead(side: V, yaw: f32, pitch: f32) -> bool {
    len(flat(side)) < 24. || dot(side, look(yaw, 0.)) > 0. || dot(side, look(yaw, pitch)) > 0.
}

#[derive(Default)]
pub(super) struct Bomb {
    pub obj: Object,
    path: VecDeque<(u32, V)>,
    side: u8,
    launched: u32,
    speed: f32,
    grace: f32,
    offset: V,
    incoming: V,
    lock: u32,
    free: u32,
    pick: u32,
    bounce: u32,
    best: f32,
    progress: u32,
    tunnel: u32,
    probe: u32,
    waypoint: Option<V>,
}
impl Bomb {
    pub(super) fn id(&self) -> u32 {
        self.obj.id
    }
    pub(super) fn latched(&self) -> bool {
        self.obj.state == Flight::Latched
    }
    pub(super) fn protected(&self, id: u32) -> bool {
        matches!(self.obj.state, Flight::Held | Flight::Latched) && self.obj.target == id
    }
    fn record(&mut self, now: u32) {
        if self.path.len() == HISTORY {
            self.path.pop_front();
        }
        self.path.push_back((now, self.obj.pos));
    }
    fn huntable(&self, r: Rider, now: u32) -> bool {
        r.alive
            && if self.side == 3 {
                r.id != self.obj.owner
            } else if self.side != 0 {
                r.team == self.side
            } else {
                r.id != self.obj.owner || now >= self.launched + 1200
            }
    }
    fn speed_now(&self, now: u32) -> f32 {
        let age = (now - self.launched) as f32 * 0.001;
        let chase = 35. * age + 55. * (age - 1.).max(0.).powi(2);
        (self.speed * if self.obj.hot { 1.5 } else { 1. } + chase).min(4000.)
    }
}

fn hand(world: &impl World, r: Rider) -> V {
    let a = chest(r);
    let b = add(a, add(mul(look(r.yaw, 0.), 30.), up(2.)));
    lerp(a, b, world.trace(a, b, 7.).map_or(1., |(f, _)| f))
}

impl Match {
    pub(super) fn serve(&mut self, side: u8, preferred: u32) {
        let now = self.s.now_ms;
        self.bomb = Bomb::default();
        if self.s.phase == Phase::Live && !self.contested(true) {
            return;
        }
        let Some((i, &r)) = self
            .s
            .riders
            .iter()
            .enumerate()
            .filter(|(_, r)| r.alive)
            .min_by_key(|(i, r)| {
                (
                    r.id != preferred,
                    !self.s.ffa && r.team != side,
                    self.players[*i].served,
                    r.id,
                )
            })
        else {
            return;
        };
        self.players[i].served = now;
        let begin = if self.s.phase == Phase::Freeze {
            self.s.until_ms
        } else {
            now
        };
        let deadline_ms = begin.max(r.dizzy_until).max(r.ready_ms) + 3000;
        self.bomb.obj = Object {
            id: self.key(),
            kind: Kind::Bomb,
            state: Flight::Held,
            owner: r.id,
            target: r.id,
            pos: chest(r),
            since_ms: now,
            deadline_ms,
            ..Object::default()
        };
        self.bomb.speed = 800.;
    }
    fn aimed(&self, world: &impl World) -> u32 {
        let b = self.bomb.obj;
        let dir = unit(b.vel);
        let mut best = f32::INFINITY;
        let mut id = 0;
        for &r in &self.s.riders {
            if !self.bomb.huntable(r, self.s.now_ms) {
                continue;
            }
            let d = sub(chest(r), b.pos);
            let cos = dot(unit(d), dir);
            let score = (1. - cos) * 4000. + len(d) * 0.25;
            if cos >= 0.8660254 && len(d) <= 4000. && score < best && clear(world, b.pos, chest(r))
            {
                best = score;
                id = r.id;
            }
        }
        id
    }
    fn launch(&mut self, world: &impl World, i: usize) {
        let now = self.s.now_ms;
        let r = self.s.riders[i];
        let b = self.bomb.obj;
        let serve = b.state == Flight::Held;
        let hot = !self.s.ffa && !serve && self.bomb.side != 0 && self.bomb.side != r.team;
        let speed = if serve || hot {
            self.bomb.speed
        } else {
            (self.bomb.speed * 1.2).min(3200.)
        };
        let dir = look(r.yaw, r.pitch.clamp(-60., 50.));
        let side = if self.s.phase == Phase::Live && self.s.ffa {
            3
        } else if self.s.phase == Phase::Live {
            3 - r.team
        } else {
            0
        };
        let pos = if serve { hand(world, r) } else { b.pos };
        let obj = Object {
            id: self.key(),
            kind: Kind::Bomb,
            state: Flight::Flying,
            owner: r.id,
            pos,
            hot,
            hits: if serve { 0 } else { b.hits.saturating_add(1) },
            since_ms: now,
            deadline_ms: now + 45000,
            ..Object::default()
        };
        let mut path = std::mem::take(&mut self.bomb.path);
        path.clear();
        path.reserve(HISTORY);
        self.bomb = Bomb {
            obj,
            path,
            speed,
            side,
            launched: now,
            progress: now,
            best: f32::INFINITY,
            ..Bomb::default()
        };
        self.bomb.obj.vel = mul(
            dir,
            self.bomb.speed_now(now) + 0.3 * dot(dir, r.vel).max(0.),
        );
        self.bomb.lock = self.aimed(world);
        self.bomb.obj.target = self.bomb.lock;
        self.bomb.free = if self.bomb.lock == 0 { now + 1000 } else { now };
        self.bomb.pick = now + 150;
        self.bomb.record(now);
        let r = &mut self.s.riders[i];
        r.hit_ms = now;
        if !serve && self.s.phase == Phase::Live {
            r.hits = r.hits.saturating_add(1);
        }
        self.players[i].swing.flight = 0;
    }

    /// In front as they clicked, or as the bat gets there: `view` and `at` are
    /// those two moments as that player saw them.
    fn facing(&self, i: usize, view: u32, at: u32) -> bool {
        let p = &self.players[i];
        let newest = self.bomb.path.back().map_or(view, |v| v.0);
        let side = |t: u32| {
            bomb_side(t.min(newest), self.bomb.launched, |t| {
                let bomb = sample(&self.bomb.path, t, lerp)?;
                Some(sub(bomb, chest(p.at(t)?)))
            })
        };
        let turned = self.s.riders[i];
        side(view).is_some_and(|d| bomb_ahead(d, p.swing.yaw, p.swing.pitch))
            || side(at).is_some_and(|d| bomb_ahead(d, turned.yaw, turned.pitch))
    }

    fn returnable(&mut self, world: &impl World, i: usize) -> bool {
        let now = self.s.now_ms;
        let r = self.s.riders[i];
        let s = self.players[i].swing;
        let b = self.bomb.obj;
        if !r.alive || r.swing_ms == 0 || s.flight != b.id {
            return false;
        }
        let age = now - r.swing_ms;
        if b.state == Flight::Held {
            return b.target == r.id
                && age >= 50
                && r.swing_ms <= b.deadline_ms + self.players[i].rtt.min(650);
        }
        let view = s.view.max(r.swing_ms.saturating_sub(650));
        let sending = if self.s.ffa {
            r.id == b.owner
        } else {
            self.bomb.side != 0 && r.team != self.bomb.side
        };
        if view < self.bomb.launched
            || sending && (b.hot || b.state != Flight::Flying || view == self.bomb.launched)
            || b.owner == r.id && view + age < self.bomb.launched + 300
        {
            return false;
        }
        let latched = self.bomb.latched() && r.id == b.target;
        let grace = if latched { self.bomb.grace } else { 0. };
        let (first, last, late) = bomb_swing(b.hits, b.hot, grace);
        if age < first || age.saturating_sub(STEP_MS) > last {
            return false;
        }
        self.players[i].swing.tried = true;
        if latched && i64::from(view) + late > i64::from(b.since_ms) {
            return false;
        }
        if !self.facing(i, view, view + age) {
            return false;
        }
        for t in age.saturating_sub(STEP_MS).max(first)..=age.min(last) {
            let at = view + t;
            let landed = self.bomb.latched() && at >= b.since_ms;
            if landed && !latched {
                continue;
            }
            let pos = if landed {
                b.pos
            } else if let Some(v) = sample(&self.bomb.path, at, lerp) {
                v
            } else {
                continue;
            };
            let Some(pose) = self.players[i].at(if b.target == r.id && !landed {
                at
            } else {
                r.swing_ms + t
            }) else {
                continue;
            };
            let c = chest(pose);
            if len(sub(pos, c)) <= BOMB_REACH && (latched || clear(world, c, pos)) {
                return true;
            }
        }
        false
    }
    fn swings(&mut self, world: &impl World) -> bool {
        let now = self.s.now_ms;
        let mut hit = None;
        for i in 0..self.players.len() {
            let r = self.s.riders[i];
            if r.swing_ms == 0 || !r.alive {
                continue;
            }
            if self.returnable(world, i) && hit.is_none() {
                hit = Some(i);
            }
            let s = &mut self.players[i].swing;
            if hit != Some(i) && now - r.swing_ms > 380 && s.tried && !s.landed && s.flight != 0 {
                self.s.riders[i].ready_ms = r.swing_ms + 1380;
                s.tried = false;
            }
        }
        if let Some(i) = hit {
            self.launch(world, i);
            return true;
        }
        false
    }
    fn explode(&mut self, world: &impl World, i: usize) {
        let b = self.bomb.obj;
        let r = self.s.riders[i];
        let by = if b.state == Flight::Held { 0 } else { b.owner };
        let v = if self.bomb.latched() {
            self.bomb.incoming
        } else {
            b.vel
        };
        self.knockout(world, i, by, blow::blast(r, b.pos, v, b.hot));
        self.serve(3 - r.team, by);
    }
    fn latch(&mut self, i: usize) {
        let now = self.s.now_ms;
        let r = self.s.riders[i];
        let b = &mut self.bomb;
        b.incoming = b.obj.vel;
        b.offset = sub(b.obj.pos, r.pos);
        b.grace = 0.1 + ((len(sub(b.obj.vel, r.vel)) - 900.) / 9000.).clamp(0., 0.08);
        let (_, late) = bomb_window(b.obj.hits, b.obj.hot, b.grace);
        b.obj.state = Flight::Latched;
        b.obj.target = r.id;
        b.obj.vel = [0.; 3];
        b.obj.since_ms = now;
        // This delay admits the last legal press plus jitter. It is not
        // additional skill grace; returnable still tests the click timestamp.
        b.obj.deadline_ms =
            now + self.players[i].rtt.min(650) + (-late * 1000.).max(0.).round() as u32 + 120;
    }

    fn choose_target(&mut self, world: &impl World) {
        let now = self.s.now_ms;
        let old = self.bomb.obj.target;
        if old != 0
            && self.index(old).is_none_or(|i| {
                self.players[i].warped || !self.bomb.huntable(self.s.riders[i], now)
            })
        {
            self.bomb.lock = 0;
            self.bomb.free = now;
            self.bomb.pick = now;
        }
        if now < self.bomb.pick {
            return;
        }
        self.bomb.pick = now + 150;
        if now < self.bomb.free {
            self.bomb.lock = self.aimed(world);
            if self.bomb.lock != 0 {
                self.bomb.free = now;
            }
        }
        let id = if self.bomb.lock != 0 || now < self.bomb.free {
            self.bomb.lock
        } else {
            let score = |r: &Rider| {
                len(sub(chest(*r), self.bomb.obj.pos)) * if r.id == old { 0.8 } else { 1. }
            };
            self.s
                .riders
                .iter()
                .filter(|&&r| self.bomb.huntable(r, now))
                .min_by(|a, b| score(a).total_cmp(&score(b)))
                .map_or(0, |r| r.id)
        };
        if old != id {
            self.bomb.obj.target = id;
            self.bomb.progress = now;
            self.bomb.best = f32::INFINITY;
            self.bomb.probe = 0;
            self.bomb.waypoint = None;
        }
    }

    fn steer(&mut self, world: &impl World) {
        let now = self.s.now_ms;
        let b = &mut self.bomb;
        let o = b.obj.pos;
        let mut speed = b.speed_now(now);
        let mut want = unit(b.obj.vel);
        let mut turn = 2.6;
        if now >= b.launched + 300 && now >= b.bounce {
            if let Some(&r) = self.s.rider(b.obj.target) {
                let dist = len(sub(chest(r), o));
                let aim = add(chest(r), mul(r.vel, 0.6 * (dist / speed).min(0.4)));
                if dist + 24. < b.best {
                    b.progress = now;
                    b.best = dist;
                }
                if now >= b.probe {
                    b.probe = now + 60;
                    if world.trace(o, aim, 7.).is_none() {
                        b.waypoint = None;
                        b.tunnel = 0;
                    } else if now > b.progress + 2200 {
                        // Disconnected rooms: the old stuck recovery tunnels
                        // only until there is a clear route again.
                        b.tunnel = now + 4000;
                        b.progress = now;
                        b.waypoint = None;
                    } else if b.tunnel <= now
                        && b.waypoint
                            .is_none_or(|p| len(sub(p, o)) < 64. || world.trace(o, p, 7.).is_some())
                    {
                        b.waypoint = waypoint(world, o, aim);
                        b.probe = now + 250;
                    }
                }
                want = unit(sub(b.waypoint.unwrap_or(aim), o));
                turn *= 1. + 2. * ((320. - dist) / 240.).clamp(0., 1.);
            } else if now >= b.free {
                speed *= 0.35;
            }
        }
        let dv = cap(sub(mul(want, speed), b.obj.vel), turn * speed * DT);
        b.obj.vel = add(b.obj.vel, dv);
    }
    fn bomb_fly(&mut self, world: &impl World) {
        let now = self.s.now_ms;
        self.choose_target(world);
        if now >= self.bomb.obj.deadline_ms {
            if let Some(i) = self.index(self.bomb.obj.target) {
                self.explode(world, i);
            } else {
                self.serve(self.bomb.side, 0);
            }
            return;
        }
        self.steer(world);
        let mut start = 0.;
        for _ in 0..3 {
            let b = self.bomb.obj;
            let end = add(b.pos, mul(b.vel, (1. - start) * DT));
            let wall = if self.bomb.tunnel > now {
                None
            } else {
                world.trace(b.pos, end, 7.)
            };
            let f = wall.map_or(1., |(f, _)| f);
            let stop = lerp(b.pos, end, f);
            let finish = start + (1. - start) * f;
            let mut hit = None;
            for (i, &r) in self.s.riders.iter().enumerate() {
                if !self.bomb.huntable(r, now) {
                    continue;
                }
                let prev = self.players[i].at(now - STEP_MS).unwrap_or(r);
                if let Some(t) = body(b.pos, stop, pose(prev, r, start), pose(prev, r, finish), 9.)
                    && hit.is_none_or(|(_, best)| t < best)
                {
                    hit = Some((i, t));
                }
            }
            if let Some((i, t)) = hit {
                self.bomb.obj.pos = lerp(b.pos, stop, t);
                self.latch(i);
                break;
            }
            self.bomb.obj.pos = stop;
            let Some((_, normal)) = wall else {
                break;
            };
            self.bomb.obj.pos = add(stop, mul(normal, 0.05));
            self.bomb.obj.vel = mul(sub(b.vel, mul(normal, 2. * dot(b.vel, normal))), 0.85);
            self.bomb.bounce = now + 120;
            self.bomb.free = now;
            start = finish;
        }
        self.bomb.record(now);
    }

    pub(super) fn bomb_tick(&mut self, world: &impl World, play: bool) {
        let now = self.s.now_ms;
        // Dropped sticks use the shared pickup pass; no map stock here.
        if play && !self.balls.is_empty() {
            self.battle(world, true);
        }
        if self.bomb.id() == 0 {
            self.serve(0, 0);
        }
        let b = self.bomb.obj;
        if b.id == 0 {
            return;
        }
        if b.state != Flight::Flying {
            let Some(i) = self.index(b.target).filter(|&i| self.s.riders[i].alive) else {
                if self.bomb.latched() {
                    self.bomb.obj.state = Flight::Flying;
                    self.bomb.obj.target = 0;
                    self.bomb.obj.vel = self.bomb.incoming;
                    self.bomb.obj.since_ms = self.bomb.launched;
                    self.bomb.obj.deadline_ms = self.bomb.launched + 45000;
                    self.bomb.pick = 0;
                    self.bomb.lock = 0;
                    self.bomb.path.clear();
                    self.bomb.record(now);
                } else {
                    self.serve(0, 0);
                }
                return;
            };
            let r = self.s.riders[i];
            self.bomb.obj.pos = if self.bomb.latched() {
                add(r.pos, self.bomb.offset)
            } else {
                hand(world, r)
            };
            if self.s.phase == Phase::Freeze {
                return;
            }
            if self.swings(world) {
                return;
            }
            let lag = self.players[i].rtt.min(650);
            let pending = r.swing_ms != 0
                && self.players[i].swing.flight == b.id
                && now - r.swing_ms < if self.bomb.latched() { 380 } else { 50 };
            if now >= b.deadline_ms + if self.bomb.latched() { 0 } else { lag } && !pending {
                self.explode(world, i);
            }
        } else if play && !self.swings(world) {
            self.bomb_fly(world);
        }
    }
}

// Bounded fan of escape probes. Prefer a second leg in sight, otherwise
// retain the closest reachable detour until the next progress check.
fn waypoint(world: &impl World, from: V, aim: V) -> Option<V> {
    let d = sub(aim, from);
    let yaw = d[1].atan2(d[0]).to_degrees();
    let mut score = f32::INFINITY;
    let mut best = None;
    for (turn, pitch) in [
        (60., 0.),
        (-60., 0.),
        (95., 0.),
        (-95., 0.),
        (0., -65.),
        (0., 65.),
        (150., 0.),
        (-150., 0.),
    ] {
        let p = add(from, mul(look(yaw + turn, pitch), 384.));
        let f = world.trace(from, p, 7.).map_or(1., |(f, _)| f);
        if f < 0.25 {
            continue;
        }
        let at = lerp(from, p, f * 0.9);
        let cost = len(sub(at, aim))
            + if world.trace(at, aim, 7.).is_some() {
                1000.
            } else {
                0.
            };
        if cost < score {
            score = cost;
            best = Some(at);
        }
    }
    best
}
