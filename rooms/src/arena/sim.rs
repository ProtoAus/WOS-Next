// SPDX-License-Identifier: GPL-2.0-or-later
//! One authoritative tick per call. Network batches change the latest controls,
//! never the number of movement steps. No wall clock, transport or renderer.
use super::*;
use std::collections::VecDeque;

#[path = "sim/geometry.rs"]
mod geometry;
use geometry::*;
#[path = "sim/battle.rs"]
mod battle;
#[path = "sim/blow.rs"]
mod blow;
#[path = "sim/line.rs"]
mod line;
#[path = "sim/melee.rs"]
mod melee;
use battle::Ball;
#[path = "sim/bomb.rs"]
mod bomb;
pub use battle::pace;
use bomb::Bomb;
pub use bomb::{BOMB_REACH, bomb_ahead, bomb_side, bomb_swing, bomb_window};
pub use geometry::{BALL, NEAR, chest, height, pickup, reach, shaft};
#[cfg(test)]
#[path = "sim/tests.rs"]
mod tests;

const DT: f32 = STEP_MS as f32 / 1000.;
const HISTORY: usize = 96;
const CAP: u8 = 5;
/// How many ms less than the one before it a click may have travelled.
const QUICKER: u32 = 60;

#[derive(Clone, Copy, Default)]
struct Swing {
    seq: u32,
    /// When it was clicked: as the match has it, and on that player's screen.
    at: u32,
    view: u32,
    yaw: f32,
    pitch: f32,
    weapon: Weapon,
    landed: bool,
    flight: u32,
    tried: bool,
}

#[derive(Default)]
struct Player {
    rtt: u32,
    line: line::Line,
    last: Input,
    received: u32,
    born: u32,
    history: VecDeque<(u32, Rider)>,
    swing: Swing,
    last_word: u32,
    served: u32,
    safe: V,
    warped: bool,
    immune: u32,
}

/// Bound even a claimed rendered timestamp to the measured connection.
fn view_time(now: u32, seen: u32, rtt: u32) -> u32 {
    let age = now.saturating_sub(seen);
    let offset = if seen != 0 && seen <= now && age <= rtt + 120 && age + 60 >= rtt / 2 {
        age
    } else {
        rtt
    };
    now.saturating_sub(offset.min(1000))
}

/// The buttons that still do something once a round is decided: everything
/// but a toss.
pub fn shown(mode: Mode) -> u8 {
    match mode {
        Mode::Battle => 1,
        Mode::Bomb => 3,
    }
}

/// Predict only a local edge. The caller gates on the phase and replays fresh
/// edges from the last acknowledgment. Inventory is total stock incl. fire.
pub fn predict_action(r: &mut Rider, mode: Mode, press: u8, now_ms: u32) {
    if !r.alive || now_ms < r.dizzy_until || now_ms < r.ready_ms || press & 3 == 0 {
        return;
    }
    let secondary = press & 1 == 0;
    if secondary && mode == Mode::Battle {
        if r.toss_ms != 0 {
            return;
        }
        if r.balls > 0 {
            r.balls -= 1;
            r.fires = r.fires.saturating_sub(1);
            r.toss_ms = now_ms;
            return;
        }
    }
    r.swing_ms = now_ms;
    r.swing_side = if secondary { 2 } else { 1 };
    r.ready_ms = now_ms + 650;
}

pub struct Match {
    s: Snapshot,
    // Same order as s.riders; maintained only at membership boundaries.
    players: Vec<Player>,
    balls: Vec<Ball>,
    bomb: Bomb,
    next_id: u32,
    started: u32,
    /// Not before a round, and not once it is decided: what hits counts.
    /// Everybody moves on without it, and nothing stops in the air.
    play: bool,
}

impl Match {
    pub fn new(mode: Mode) -> Self {
        Self {
            s: Snapshot {
                mode,
                ..Snapshot::default()
            },
            players: vec![],
            balls: vec![],
            bomb: Bomb::default(),
            next_id: 0,
            started: 0,
            play: false,
        }
    }

    fn key(&mut self) -> u32 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    fn index(&self, id: u32) -> Option<usize> {
        self.s.riders.iter().position(|r| r.id == id)
    }

    fn counts(&self, live: bool) -> [usize; 2] {
        let mut n = [0; 2];
        for r in &self.s.riders {
            if !live || r.alive {
                n[r.team as usize - 1] += 1;
            }
        }
        n
    }

    fn contested(&self, live: bool) -> bool {
        let [a, b] = self.counts(live);
        if self.s.ffa {
            a + b >= 2
        } else {
            a > 0 && b > 0
        }
    }
    fn membership(&mut self, world: &impl World, seats: &[Seat]) {
        for i in (0..self.players.len()).rev() {
            let r = self.s.riders[i];
            if seats.iter().any(|seat| seat.id == r.id) {
                continue;
            }
            if r.alive {
                self.drop_weapon(world, i, None);
            }
            self.disown(r.id);
            if self.bomb.obj.owner == r.id {
                self.bomb.obj.owner = 0;
            }
            self.s.riders.remove(i);
            self.players.remove(i);
        }
        for seat in seats {
            if seat.id == 0 || self.index(seat.id).is_some() || self.players.len() >= LIMIT {
                continue;
            }
            let [a, b] = self.counts(false);
            let team = if (a, self.s.score[0]) <= (b, self.s.score[1]) {
                1
            } else {
                2
            };
            self.s.riders.push(Rider {
                id: seat.id,
                team,
                vote_ffa: self.s.ffa,
                ..Rider::default()
            });
            self.players.push(Player::default());
        }
    }

    fn spawn(&mut self, world: &mut impl World, i: usize) {
        let r = self.s.riders[i];
        let ordinal = self.s.riders[..i]
            .iter()
            .filter(|p| p.team == r.team)
            .count();
        let weapon = if r.alive { r.weapon } else { Weapon::Bat };
        let balls = if self.s.mode == Mode::Battle && weapon != Weapon::Lance {
            CAP
        } else {
            0
        };
        let mut rider = Rider {
            id: r.id,
            team: r.team,
            life: self.key(),
            alive: true,
            ack: r.ack,
            kos: r.kos,
            deaths: r.deaths,
            hits: r.hits,
            wins: r.wins,
            ping: r.ping,
            vote_ffa: r.vote_ffa,
            weapon,
            balls,
            ..Rider::default()
        };
        world.spawn(&mut rider, ordinal);
        self.s.riders[i] = rider;
        let p = &mut self.players[i];
        p.history.clear();
        *p = Player {
            served: p.served,
            safe: rider.pos,
            born: self.s.now_ms,
            history: std::mem::take(&mut p.history),
            ..Player::default()
        };
        p.history.reserve(HISTORY);
    }

    fn reset(&mut self, world: &mut impl World, teams: bool) {
        // Preferences persist per seat. Only a strict majority changes rules;
        // never change a live round or let a one-person warm-up choose for all.
        if self.s.riders.len() >= 2 {
            let votes = self.s.riders.iter().filter(|r| r.vote_ffa).count();
            if votes * 2 != self.s.riders.len() {
                self.s.ffa = votes * 2 > self.s.riders.len();
            }
        }
        let teams = teams && self.contested(false);
        self.s.champion = 0;
        let winner = self.s.winner;
        self.started = self.s.now_ms;
        self.s.round = self.s.round.wrapping_add(1).max(1);
        self.s.winner = 0;
        self.s.phase = if teams { Phase::Freeze } else { Phase::Warmup };
        self.s.until_ms = if teams { self.s.now_ms + 3000 } else { 0 };
        self.balls.clear();
        self.bomb = Bomb::default();
        for i in 0..self.players.len() {
            self.spawn(world, i);
        }
        match self.s.mode {
            Mode::Battle => self.stock(world),
            Mode::Bomb => self.serve(if winner != 0 { 3 - winner } else { 0 }, 0),
        }
    }

    fn phase(&mut self, world: &mut impl World) {
        let teams = self.contested(false);
        let now = self.s.now_ms;
        match self.s.phase {
            Phase::Warmup if self.started == 0 || teams => return self.reset(world, teams),
            Phase::Freeze if !teams => return self.reset(world, false),
            Phase::Result if now >= self.s.until_ms => return self.reset(world, teams),
            _ => {}
        }
        if matches!(self.s.phase, Phase::Warmup | Phase::Freeze) {
            for i in 0..self.players.len() {
                let r = self.s.riders[i];
                if !r.alive && (r.ko_ms == 0 || now >= r.ko_ms + 3000) {
                    self.spawn(world, i);
                }
            }
        }
        if self.s.phase == Phase::Freeze && now >= self.s.until_ms {
            self.s.phase = Phase::Live;
            self.started = now;
            self.s.until_ms = now
                + if self.s.mode == Mode::Battle {
                    300_000
                } else {
                    600_000
                };
            for p in &mut self.players {
                p.history.clear();
                p.received = 0;
            }
        }
    }

    fn finish(&mut self) {
        let now = self.s.now_ms;
        let [red, blue] = self.counts(true);
        if self.contested(true) && now < self.s.until_ms {
            return;
        }
        if self.players.iter().any(|p| p.last_word > now)
            || self.bomb.latched()
            || self.balls.iter().any(Ball::pending)
        {
            return;
        }
        self.s.phase = Phase::Result;
        self.s.until_ms = now + 8000;
        if self.s.ffa {
            let mut survivors = self.s.riders.iter().filter(|r| r.alive);
            if let Some(top) = survivors.clone().max_by_key(|r| r.round_kos)
                && !survivors.any(|r| r.id != top.id && r.round_kos == top.round_kos)
            {
                self.s.champion = top.id;
            }
            let champion = self.s.champion;
            for r in self.s.riders.iter_mut().filter(|r| r.id == champion) {
                r.wins = r.wins.saturating_add(1);
            }
            self.bomb = Bomb::default();
            return;
        }
        self.s.winner = if red == blue {
            0
        } else if red > blue {
            1
        } else {
            2
        };
        if self.s.winner > 0 {
            let score = &mut self.s.score[self.s.winner as usize - 1];
            *score = score.saturating_add(1);
        }
        self.bomb = Bomb::default();
    }

    fn input(&mut self, world: &mut impl World, i: usize, seat: &Seat) {
        let now = self.s.now_ms;
        let (play, moves) = (self.play, self.s.phase != Phase::Freeze);
        let p = &mut self.players[i];
        let r = &mut self.s.riders[i];
        p.rtt = seat.rtt_ms.min(1000);
        r.ping = p.rtt as u16;
        p.warped = false;
        if r.swing_ms != 0 && now - r.swing_ms >= 650 {
            r.swing_ms = 0;
            r.swing_side = 0;
        }
        if r.dizzy_until <= now {
            r.dizzy_until = 0;
        }
        if r.ready_ms <= now {
            r.ready_ms = 0;
        }
        // Retain fresh presses even of commands that are only caught up with.
        // Consume blocked presses too, including during freeze.
        let mut ack = r.ack;
        let mut primary = None;
        let mut secondary = None;
        for cmd in p.line.next(&seat.inputs, r.ack, self.s.round) {
            if cmd.seq > ack && cmd.press & 12 != 0 {
                r.vote_ffa = cmd.press & 4 != 0;
            }
            let cmd = Input {
                yaw: cmd.yaw.rem_euclid(360.),
                pitch: cmd.pitch.clamp(-89., 89.),
                forward: cmd.forward.clamp(-450., 450.),
                side: cmd.side.clamp(-450., 450.),
                ..cmd
            };
            if cmd.seq > ack {
                ack = cmd.seq;
                p.last = cmd;
                p.received = now;
            }
            let edge = if cmd.press & 1 != 0 {
                &mut primary
            } else {
                &mut secondary
            };
            if cmd.press & 3 != 0 && edge.is_none_or(|old: Input| old.seq > cmd.seq) {
                *edge = Some(cmd);
            }
        }
        r.ack = ack;
        let mut cmd = if p.received != 0 && now - p.received <= 90 {
            p.last
        } else {
            Input {
                yaw: r.yaw,
                pitch: r.pitch,
                ..Input::default()
            }
        };
        cmd.press = 0;
        if r.alive {
            r.yaw = cmd.yaw;
            r.pitch = cmd.pitch;
            if moves {
                if r.dizzy_until > now {
                    cmd.forward = 0.;
                    cmd.side = 0.;
                    cmd.jump = false;
                    cmd.duck = r.duck;
                }
                let before = r.pos;
                world.step(r, cmd);
                // No explicit teleport flag in the adapter. Do not sweep a
                // discontinuity or let a click before a warp reach across it.
                if len(sub(r.pos, before)) > 128. {
                    p.warped = true;
                    p.born = now;
                    p.history.clear();
                    r.swing_ms = 0;
                    r.swing_side = 0;
                }
                if r.ground {
                    p.safe = r.pos;
                    if r.dizzy_until > now {
                        r.vel[0] *= 0.85;
                        r.vel[1] *= 0.85;
                    }
                }
                if p.history.len() == HISTORY {
                    p.history.pop_front();
                }
                p.history.push_back((now, *r));
            }
        }
        let trade = !r.alive && p.last_word > now;
        let since = p.born.max(self.started);
        if (moves && r.alive) || trade {
            // A delayed batch can include both a toss and its follow-up.
            let mut edges = [primary, secondary];
            if let [Some(a), Some(b)] = edges
                && a.seq > b.seq
            {
                edges.swap(0, 1);
            }
            for mut edge in edges.into_iter().flatten() {
                if !play && !trade {
                    // After the last knockout a swing is only for show.
                    edge.press &= shown(self.s.mode);
                    if edge.press == 0 {
                        continue;
                    }
                }
                // With next to no travel time the clock on their screen can be
                // a few ms ahead of this one. That is no reason to lose a click.
                edge.seen_ms = edge.seen_ms.min(now);
                if edge.seen_ms == 0 || since <= edge.seen_ms {
                    self.action(i, edge, trade);
                }
            }
        }
    }

    fn action(&mut self, i: usize, cmd: Input, trade: bool) {
        let now = self.s.now_ms;
        let r = self.s.riders[i];
        let p = &mut self.players[i];
        let view = view_time(now, cmd.seen_ms, p.rtt);
        if trade && (view >= r.ko_ms || cmd.seen_ms >= r.ko_ms || r.swing_ms != 0) {
            return;
        }
        let mut next = r;
        next.alive = true;
        // They click again as the last swing is over on their own screen. This
        // click may have travelled faster than that one.
        if (1..=QUICKER).contains(&r.ready_ms.saturating_sub(now))
            && view.saturating_sub(p.swing.view) >= r.ready_ms - p.swing.at
        {
            next.ready_ms = 0;
        }
        predict_action(&mut next, self.s.mode, cmd.press, now);
        if next.swing_ms != r.swing_ms {
            p.swing = Swing {
                seq: cmd.seq,
                at: now,
                view,
                yaw: cmd.yaw,
                pitch: cmd.pitch,
                weapon: if trade { p.swing.weapon } else { r.weapon },
                flight: self.bomb.id(),
                ..Swing::default()
            };
            if trade {
                next.yaw = cmd.yaw;
                next.pitch = cmd.pitch;
                p.last_word = now + 250;
            }
        } else if next.toss_ms != r.toss_ms && (trade || !self.toss(r, cmd.seq)) {
            return;
        }
        next.alive = r.alive;
        self.s.riders[i] = next;
    }

    /// Exactly one 15 ms step. Keep this match across ticks, including results.
    pub fn tick(&mut self, world: &mut impl World, seats: &[Seat]) -> &Snapshot {
        // Rebase only at a round boundary; leave ample room for all deadlines.
        if self.s.now_ms > u32::MAX - 1_000_000 && self.s.phase != Phase::Live {
            self.started = 0;
            self.s.now_ms = 0;
            self.s.phase = Phase::Warmup;
        }
        self.s.now_ms += STEP_MS;
        self.membership(world, seats);
        self.s.objects.clear();
        if self.players.is_empty() {
            self.s.phase = Phase::Warmup;
            self.s.until_ms = 0;
            self.s.score = [0; 2];
            self.s.ffa = false;
            self.s.champion = 0;
            self.s.winner = 0;
            self.started = 0;
            self.balls.clear();
            self.bomb = Bomb::default();
            return &self.s;
        }
        self.phase(world);
        let active = matches!(self.s.phase, Phase::Warmup | Phase::Live);
        self.play = active
            && (self.s.phase == Phase::Warmup
                || self.s.now_ms <= self.s.until_ms && self.contested(true));
        for i in 0..self.players.len() {
            if let Some(seat) = seats.iter().find(|s| s.id == self.s.riders[i].id) {
                self.input(world, i, seat);
            }
        }
        if active {
            self.melee(world);
        }
        if self.s.phase != Phase::Freeze {
            self.battle(world);
        }
        if self.s.mode == Mode::Bomb && self.s.phase != Phase::Result {
            self.bomb_tick(world);
        }
        if self.s.phase == Phase::Live {
            self.finish();
        }
        self.s.objects.extend(self.balls.iter().map(|b| b.obj));
        if self.bomb.id() != 0 {
            self.s.objects.push(self.bomb.obj);
        }
        &self.s
    }
}
