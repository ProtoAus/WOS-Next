// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn in_front(world: &impl World, attacker: Rider, target: Rider, weapon: Weapon) -> Option<f32> {
    let c = chest(attacker);
    let d = sub(c, target.pos);
    let nearest = add(
        target.pos,
        [
            d[0].clamp(-16., 16.),
            d[1].clamp(-16., 16.),
            d[2].clamp(0., height(target)),
        ],
    );
    let dist = len(sub(nearest, c));
    let speed = len(sub(target.vel, attacker.vel));
    let base = reach(weapon) + 8. + (speed * 0.012).min(28.);
    let tolerance = 10. + (speed * 0.008).min(16.);
    if dist > base + tolerance {
        return None;
    }
    let across = flat(sub(centre(target), c));
    if len(across) >= 24.
        && dot(unit(across), look(attacker.yaw, 0.)) <= if dist < 30. { -0.1 } else { 0.5 }
    {
        return None;
    }
    (clear(world, c, nearest) || clear(world, c, centre(target))).then_some(dist)
}

impl Match {
    /// False if they are out or dizzy already.
    pub(super) fn dizzy(&mut self, i: usize, direction: V) -> bool {
        let r = &mut self.s.riders[i];
        if !r.alive || r.dizzy_until > self.s.now_ms {
            return false;
        }
        r.dizzy_until = self.s.now_ms + 3000;
        if self.s.mode == Mode::Bomb {
            self.players[i].immune = r.dizzy_until + 1500;
        }
        r.swing_ms = 0;
        r.swing_side = 0;
        r.toss_ms = 0;
        r.vel = if r.ground {
            [0.; 3]
        } else {
            add(r.vel, add(mul(unit(flat(direction)), 300.), up(75.)))
        };
        true
    }

    pub(super) fn knockout(&mut self, world: &impl World, i: usize, killer: u32, hit: blow::Hit) {
        let impulse = hit.launch;
        let now = self.s.now_ms;
        let r = self.s.riders[i];
        if !r.alive {
            return;
        }
        let by = self.index(killer).filter(|&j| j != i);
        if let Some(j) = by {
            let a = &mut self.s.riders[j];
            if self.s.phase == Phase::Live {
                a.kos = a.kos.saturating_add(1);
                a.round_kos = a.round_kos.saturating_add(1);
            }
            a.hit_ms = now;
            if self.s.mode == Mode::Battle && a.alive && r.dizzy_until <= now {
                let p = &mut self.players[i];
                p.swing.weapon = r.weapon;
                if r.swing_ms != 0 && now - r.swing_ms <= 240 && !p.swing.landed {
                    p.last_word = r.swing_ms + 250;
                } else if r.ready_ms <= now {
                    p.last_word = now + (p.rtt + 80).min(400);
                }
            }
        }
        self.drop_weapon(world, i, Some(impulse));
        let live = self.s.phase == Phase::Live;
        let victim = &mut self.s.riders[i];
        victim.alive = false;
        victim.launch = impulse;
        victim.blow = Blow {
            dizzy: victim.dizzy_until > now,
            ..hit.blow
        };
        victim.deaths = victim.deaths.saturating_add(live.into());
        victim.ko_ms = now;
        victim.killer = by.map_or(0, |_| killer);
        victim.weapon = Weapon::Bat;
        victim.toss_ms = 0;
        victim.dizzy_until = 0;
    }

    /// Who the swing of `i` reaches first, and both as they stood then.
    fn victim(&self, world: &impl World, i: usize) -> Option<(usize, Rider, Rider)> {
        let now = self.s.now_ms;
        let r = self.s.riders[i];
        let age = now - r.swing_ms;
        let p = &self.players[i];
        let s = p.swing;
        if !(100..240 + STEP_MS).contains(&age) {
            return None;
        }
        let begin = (age - STEP_MS).max(100);
        let end = age.min(240);
        // Sample both clipped endpoints, interpolating turn across yaw wrap.
        // At 4k u/s per rider the relative sweep advances <= 12 units/sample.
        for n in 0..=end - begin {
            let t = begin + n;
            let mut a = p.at(r.swing_ms + t).unwrap_or(r);
            if !r.alive {
                a = r;
                a.pos = add(
                    r.pos,
                    mul(
                        r.vel,
                        (r.swing_ms + t).saturating_sub(r.ko_ms) as f32 * 0.001,
                    ),
                );
            }
            let mut best = None;
            let mut nearest = f32::INFINITY;
            for (j, &b) in self.s.riders.iter().enumerate() {
                if !b.alive
                    || b.id == r.id
                    || (!self.s.ffa && b.team == r.team)
                    || !r.alive && b.id != r.killer
                {
                    continue;
                }
                if self.s.mode == Mode::Bomb
                    && (self.players[j].immune > now || self.bomb.protected(b.id))
                {
                    continue;
                }
                let Some(target) = self.players[j].at(s.view + t) else {
                    continue;
                };
                if let Some(dist) = in_front(world, a, target, s.weapon)
                    && (dist < nearest
                        || dist == nearest
                            && best
                                .is_some_and(|(k, ..): (usize, _, _)| b.id < self.s.riders[k].id))
                {
                    nearest = dist;
                    best = Some((j, a, target));
                }
            }
            if best.is_some() {
                return best;
            }
        }
        None
    }

    pub(super) fn melee(&mut self, world: &impl World) {
        let now = self.s.now_ms;
        for i in 0..self.players.len() {
            let r = self.s.riders[i];
            let p = &self.players[i];
            if r.swing_ms == 0
                || p.swing.landed
                || (if r.alive {
                    !self.play
                } else {
                    p.last_word <= now
                })
            {
                continue;
            }
            let Some((j, from, target)) = self.victim(world, i) else {
                continue;
            };
            let weapon = self.players[i].swing.weapon;
            let (vel, age) = (self.s.riders[j].vel, now - r.swing_ms);
            let hit = blow::bat(from, target, vel, weapon, r.swing_side, age);
            self.players[i].swing.landed = true;
            self.players[i].last_word = 0;
            self.s.riders[i].hit_ms = now;
            match self.s.mode {
                Mode::Battle => self.knockout(world, j, r.id, hit),
                Mode::Bomb => {
                    self.dizzy(j, hit.way);
                }
            }
        }
    }
}
