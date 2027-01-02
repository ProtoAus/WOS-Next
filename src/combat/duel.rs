// SPDX-License-Identifier: GPL-2.0-or-later
//! Two riders and a bomb, the match itself, and one screen next to it: what
//! that screen shows as a hit has to be one.
use super::*;
use surf_rooms::arena::{
    Seat, World,
    sim::{Match, chest},
};

/// A floor without an end. Sideways is as fast as they ask for.
struct Floor;
impl World for Floor {
    fn spawn(&mut self, r: &mut Rider, _: usize) {
        r.pos = [if r.id == 1 { 0. } else { 1100. }, 0., 0.];
        r.yaw = if r.id == 1 { 0. } else { 180. };
        r.ground = true;
        r.eye = 56.;
    }
    fn step(&mut self, r: &mut Rider, input: Input) {
        r.vel = [0., input.side * 2.5, 0.];
        r.pos = add(r.pos, scale(r.vel, STEP_MS as f32 * 0.001));
    }
    fn trace(&self, a: V, b: V, radius: f32) -> Option<(f32, V)> {
        (b[2] < radius && a[2] >= radius).then(|| ((a[2] - radius) / (a[2] - b[2]), [0., 0., 1.]))
    }
    fn pickups(&self) -> Vec<(Kind, V)> {
        vec![]
    }
}
struct Dice(u32);
impl Dice {
    fn roll(&mut self, lo: f32, hi: f32) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        lo + (hi - lo) * (self.0 >> 8) as f32 / 16_777_216.
    }
}
fn arrives(s: &Snapshot, id: u32) -> Option<(f32, V)> {
    let o = s.objects.iter().find(|o| o.kind == Kind::Bomb)?;
    let way = sub(o.pos, chest(*s.rider(id)?));
    let due = match o.state {
        Flight::Flying => 1000. * length(way) / length(o.vel).max(1.),
        Flight::Latched => -(s.now_ms.saturating_sub(o.since_ms) as f32),
        _ => 0.,
    };
    (o.target == id).then_some((due, way))
}
/// Hits heard, hits there were, and hits heard that were none.
fn duel(seed: u32, ping: f32, minutes: u32) -> [usize; 3] {
    let mut dice = Dice(seed);
    let mut game = Match::new(Mode::Bomb);
    let mut seats = [1, 2].map(|id| Seat {
        id,
        rtt_ms: if id == 1 { ping as u32 } else { 0 },
        inputs: vec![],
    });
    let start = Instant::now();
    let real = |ms: f64| start + Duration::from_secs_f64(ms * 0.001);
    let mut me = Session::new(Mode::Bomb);
    (me.id, me.live) = (1, true);
    let mut down: VecDeque<(f64, Snapshot)> = VecDeque::new();
    let mut up: VecDeque<(f64, Input)> = VecDeque::new();
    let (mut tick, mut command) = (0., 7.);
    let (mut heard, mut hits) = (vec![], vec![]);
    let (mut plan, mut off, mut side, mut foe) = (200., 0., 1., 0);
    let (mut last_hit, mut foe_seq) = (0, 0);
    let end = f64::from(minutes) * 60_000.;
    let mut ms = 0.;
    while ms < end {
        ms += 1.;
        if ms >= tick {
            tick += 15. + f64::from(dice.roll(-1., 1.)) * 0.5;
            while up.front().is_some_and(|(at, _)| *at <= ms) {
                seats[0].inputs.push(up.pop_front().unwrap().1);
            }
            let s = game.tick(&mut Floor, &seats).clone();
            seats.iter_mut().for_each(|s| s.inputs.clear());
            let r = *s.rider(1).unwrap();
            if r.hit_ms != last_hit && r.hit_ms != 0 {
                hits.push(r.hit_ms);
            }
            last_hit = r.hit_ms;
            foe_seq += 1;
            let due = arrives(&s, 2).filter(|(due, _)| *due < 190. && s.now_ms > foe + 700);
            if due.is_some() {
                foe = s.now_ms;
            }
            seats[1].inputs.push(Input {
                seq: foe_seq,
                seen_ms: s.now_ms,
                round: s.round,
                press: u8::from(due.is_some()),
                yaw: 180.,
                ..Input::default()
            });
            if s.now_ms % 30 == 0 {
                let at = ms + f64::from(dice.roll(0., 0.5) * ping);
                down.push_back((at.max(down.back().map_or(0., |d| d.0)), s));
            }
        }
        while down.front().is_some_and(|(at, _)| *at <= ms) {
            let (_, s) = down.pop_front().unwrap();
            let r = *s.rider(1).unwrap();
            let old = me.latest.rider(1).copied();
            if s.round != me.latest.round || old.is_none_or(|o| o.life != r.life) {
                me.recycle();
                me.gestures.clear();
                me.history.clear();
                me.clock = s.now_ms;
                me.pace = steady::Pace::start(s.now_ms);
            } else {
                me.echoed(r);
            }
            me.latest = s.clone();
            me.received = real(ms);
            if me.history.len() >= HISTORY {
                me.history.pop_front();
            }
            me.history.push_back(s);
        }
        if me.history.is_empty() || ms % 4. != 0. {
            continue;
        }
        me.pace.step(real(ms), me.latest.now_ms, me.received);
        let clock = me.pace.at as u32;
        me.clock = clock.max(me.latest.now_ms).max(me.clock);
        let clock = me.clock;
        let r = *me.latest.rider(1).unwrap();
        // The picture, as Session::present makes it.
        let mut s = me.latest.clone();
        let dt = (me.pace.at - f64::from(s.now_ms)).clamp(-30., 60.) as f32 * 0.001;
        s.now_ms = s.now_ms.max(clock);
        for p in &mut s.riders {
            p.pos = add(p.pos, scale(p.vel, dt));
        }
        for o in s.objects.iter_mut().filter(|o| o.state == Flight::Flying) {
            o.pos = add(o.pos, scale(o.vel, dt));
        }
        let yaw = arrives(&s, 1).map_or(0., |(_, d)| d[1].atan2(d[0]).to_degrees()) + off;
        if ms >= command {
            command += 15.;
            me.seq += 1;
            let local = me.local(r, clock);
            let ready = r.alive && local.ready_ms <= clock && local.dizzy_until <= clock;
            let click = ready
                && super::buttons(&me.latest) == 3
                && arrives(&s, 1).is_some_and(|d| d.0 < plan);
            let input = Input {
                seq: me.seq,
                seen_ms: clock,
                round: me.latest.round,
                press: u8::from(click),
                yaw,
                side: 200. * side,
                ..Input::default()
            };
            if click {
                assert!(me.gesture(Rider { yaw, ..local }, 1, clock, me.seq));
                plan = if dice.roll(0., 1.) < 0.6 {
                    dice.roll(0., 260.)
                } else {
                    dice.roll(-190., 420.)
                };
                off = dice.roll(-1., 1.).powi(3) * 170.;
                side = if r.pos[1].abs() > 400. {
                    -r.pos[1].signum()
                } else {
                    dice.roll(-1., 1.)
                };
            }
            let at = ms + f64::from(dice.roll(0., 0.5) * ping);
            me.sent = [me.sent[1], input];
            up.push_back((at.max(up.back().map_or(0., |u| u.0)), input));
        }
        let then = *s.rider(1).unwrap();
        let local = Rider {
            yaw,
            ..me.local(r, clock)
        };
        let known = flight::Known {
            map: None,
            history: &me.history,
            then,
            sent: me.sent,
        };
        if me.flight.show(&known, &mut s, local, &me.gestures) {
            heard.push(clock);
        }
    }
    let none = |at: &&u32| !hits.iter().any(|h| h.abs_diff(**at) < 200);
    let none = heard.iter().filter(none).count();
    [heard.len(), hits.len(), none]
}
#[test]
fn a_hit_you_hear_is_a_hit() {
    for ping in [0., 5., 10., 60.] {
        let mut sum = [0; 3];
        for seed in 1..=3 {
            let n = duel(seed * 77 + ping as u32, ping, 12);
            sum.iter_mut().zip(n).for_each(|(a, b)| *a += b);
        }
        let [heard, hits, none] = sum;
        assert!(hits > 20 && heard > 5, "{ping}: {sum:?}");
        assert_eq!(none, 0, "{ping}: {sum:?}");
        // With a way to go, most of them at once and not with the answer.
        assert!(ping < 50. || heard * 10 > hits * 6, "{sum:?}");
    }
}

/// The bomb chases somebody who surfs away sideways, sits on them and goes
/// off: a replay of that at 400 pictures a second. The camera may not jump,
/// nor start or stop from one picture to the next.
#[test]
fn the_replay_of_a_blast_is_one_smooth_ride() {
    let mut game = Match::new(Mode::Bomb);
    let mut seats = [1, 2].map(|id| Seat {
        id,
        rtt_ms: 20,
        inputs: vec![],
    });
    let mut history: VecDeque<Snapshot> = VecDeque::new();
    let mut victim = None;
    for seq in 1..4000 {
        let s = game.tick(&mut Floor, &seats).clone();
        let held = |id| {
            let at = |o: &Object| o.state == Flight::Held && o.target == id;
            s.phase == Phase::Live && s.objects.iter().any(at)
        };
        for (seat, turn) in seats.iter_mut().zip([0., 180.]) {
            seat.inputs = vec![Input {
                seq,
                seen_ms: s.now_ms,
                round: s.round,
                press: u8::from(held(seat.id)),
                yaw: turn,
                side: if seat.id == 2 { 400. } else { 0. },
                ..Input::default()
            }];
        }
        let out = s.rider(2).filter(|r| !r.alive && s.phase != Phase::Warmup);
        victim = victim.or(out.copied());
        if s.now_ms % 30 == 0 {
            history.push_back(s);
        }
        if victim.is_some_and(|v| history.back().unwrap().now_ms > v.ko_ms + 3000) {
            break;
        }
    }
    let victim = victim.unwrap();
    assert!(victim.killer == 1);
    let start = Instant::now();
    let mut replay = Replay::new(start, 0, &victim, Shot::default());
    let fallen = |at| {
        let none = |_: V, _: V, _: f32| None;
        fall::Fall::new(&none, |_| vec![], victim, false, 0).at(at, false)
    };
    let mut last: Option<(Shot, V, [f32; 2])> = None;
    let mut real = 0f64;
    let (mut jerk, mut spin) = (0f32, 0f32);
    while real < 4600. {
        // Pictures are never quite the same time apart.
        let dt = 2.5 + 0.9 * (real * 1.7).sin();
        real += dt;
        let now = start + Duration::from_secs_f64(real * 0.001);
        let (at, eyes) = match replay.stage(now) {
            Stage::Eyes(at) => (at, true),
            Stage::Outside(at) => (at, false),
            _ => break,
        };
        let (frame, next) = recorded(&history, at).unwrap();
        let mut s = frame.clone();
        between(&mut s, next.unwrap(), at);
        let secs = dt as f32 * 0.001;
        let flying = s.objects.iter().any(|o| o.state != Flight::Held);
        let shot = if eyes {
            let (shot, who) = replay.eyes(None, &s, 2, at).unwrap();
            assert!(who == 0 || !flying, "{at}: through the eyes of {who}");
            if who != 0 {
                continue;
            }
            shot
        } else {
            replay.outside(None, at, Some(&fallen(at)))
        };
        if let Some((was, speed, turned)) = last {
            let v = scale(sub(shot.eye, was.eye), 1. / secs);
            let w = [
                (shot.yaw - was.yaw + 180.).rem_euclid(360.) - 180.,
                shot.pitch - was.pitch,
            ]
            .map(|a| a / secs);
            if speed != [f32::MAX; 3] {
                let change = length(sub(v, speed));
                let twist = (w[0] - turned[0]).hypot(w[1] - turned[1]);
                jerk = jerk.max(change);
                spin = spin.max(twist);
                let left = at - f64::from(victim.ko_ms);
                assert!(change < 200., "{left:.0} ms: {change:.0} u/s at once");
                assert!(twist < 12., "{left:.0} ms: {twist:.0} deg/s at once");
            }
            last = Some((shot, v, w));
        } else {
            last = Some((shot, [f32::MAX; 3], [0.; 2]));
        }
    }
    println!("at most {jerk:.0} u/s and {spin:.0} deg/s from one picture to the next");
    assert!(last.is_some() && real > 4500.);
}
