// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

#[derive(Default)]
struct Court {
    distance: f32,
    wall: Option<f32>,
    stock: Vec<(Kind, V)>,
    steps: usize,
    moves: Vec<(u32, Input)>,
    warp: Option<(u32, V)>,
}
impl World for Court {
    fn spawn(&mut self, r: &mut Rider, n: usize) {
        r.pos = [
            if r.team == 1 { 0. } else { self.distance },
            n as f32 * 256.,
            0.,
        ];
        r.yaw = if r.team == 1 { 0. } else { 180. };
        r.ground = true;
        r.eye = 56.;
    }
    fn step(&mut self, r: &mut Rider, cmd: Input) {
        self.steps += 1;
        self.moves.push((r.id, cmd));
        r.pos = add(r.pos, mul(r.vel, DT));
        r.duck = cmd.duck;
        if let Some((id, pos)) = self.warp
            && r.id == id
        {
            r.pos = pos;
            self.warp = None;
        }
    }
    fn trace(&self, a: V, b: V, radius: f32) -> Option<(f32, V)> {
        if let Some(x) = self.wall {
            let sign = if a[0] < x { 1. } else { -1. };
            let dx = (x - a[0]) * sign - radius;
            let length = (b[0] - a[0]) * sign;
            if length > 0. && length >= dx {
                return Some(((dx / length).max(0.), [-sign, 0., 0.]));
            }
        }
        if b[2] < radius && a[2] >= radius {
            return Some(((a[2] - radius) / (a[2] - b[2]), up(1.)));
        }
        None
    }
    fn pickups(&self) -> Vec<(Kind, V)> {
        self.stock.clone()
    }
}
struct Game {
    m: Match,
    w: Court,
    seats: Vec<Seat>,
    seq: u32,
}
impl Game {
    fn new(mode: Mode, n: u32, distance: f32) -> Self {
        let seats = (1..=n)
            .map(|id| Seat {
                id,
                ..Seat::default()
            })
            .collect();
        Self {
            m: Match::new(mode),
            w: Court {
                distance,
                ..Court::default()
            },
            seats,
            seq: 0,
        }
    }
    fn live(mode: Mode, distance: f32) -> Self {
        let mut g = Self::new(mode, 2, distance);
        g.advance(201);
        assert_eq!(g.m.s.phase, Phase::Live);
        g
    }
    fn advance(&mut self, n: usize) {
        for _ in 0..n {
            self.m.tick(&mut self.w, &self.seats);
            self.seq += 1;
            for s in &mut self.seats {
                s.inputs.clear();
            }
        }
    }
    fn press(&mut self, i: usize, key: u8) {
        let s = &mut self.seats[i];
        s.inputs.push(Input {
            seq: self.seq + 1,
            round: self.m.s.round,
            press: key,
            yaw: self.m.s.riders[i].yaw,
            pitch: self.m.s.riders[i].pitch,
            ..Input::default()
        });
    }
    fn launch(&mut self) {
        self.press(0, 1);
        self.advance(5);
        assert_eq!(self.m.bomb.obj.state, Flight::Flying);
        assert_eq!(self.m.bomb.obj.owner, 1);
    }
    fn wait_latch(&mut self) {
        for _ in 0..300 {
            if self.m.bomb.latched() {
                return;
            }
            self.advance(1);
        }
        panic!("no latch: {:?}", self.m.bomb.obj);
    }
}

#[test]
fn majority_at_boundary_and_no_colour_allies_in_ffa() {
    for mode in Mode::BOTH {
        let mut g = Game::new(mode, 3, 600.);
        g.advance(201);
        g.press(0, 4);
        g.press(1, 4);
        g.advance(1);
        assert!(!g.m.s.ffa);
        g.m.s.until_ms = g.m.s.now_ms;
        g.advance(1);
        assert_eq!(g.m.s.phase, Phase::Result);
        g.advance(534);
        assert!(g.m.s.ffa);
        g.advance(200);
        g.m.s.riders[1].alive = false;
        g.advance(1);
        assert_eq!(g.m.s.phase, Phase::Live);
        g.m.s.riders[0].round_kos = 2;
        g.m.s.until_ms = g.m.s.now_ms;
        g.advance(1);
        assert_eq!(g.m.s.champion, 1);
        assert_eq!(g.m.s.winner, 0);
    }
}
#[test]
fn phases_freeze_queue_result_and_empty() {
    let mut g = Game::new(Mode::Battle, 1, 60.);
    g.advance(1);
    assert_eq!(
        (g.m.s.phase, g.m.s.objects.len(), g.m.s.now_ms),
        (Phase::Warmup, 6, 15)
    );
    let life = g.m.s.riders[0].life;
    g.seats.push(Seat {
        id: 2,
        ..Seat::default()
    });
    g.advance(1);
    assert_eq!(g.m.s.phase, Phase::Freeze);
    assert_ne!(g.m.s.riders[0].life, life);
    g.press(0, 1);
    g.seats[0].inputs[0].yaw = 32.;
    g.advance(199);
    assert_eq!(g.w.steps, 1);
    assert_eq!(g.m.s.riders[0].yaw, 32.);
    g.advance(1);
    assert_eq!(g.m.s.phase, Phase::Live);
    assert_eq!(g.m.s.until_ms - g.m.s.now_ms, 300_000);
    assert_eq!(g.m.s.riders[0].swing_ms, 0);
    g.seats.push(Seat {
        id: 3,
        ..Seat::default()
    });
    g.advance(1);
    assert!(!g.m.s.riders[2].alive);
    g.press(0, 1);
    g.advance(16);
    assert_eq!(
        (g.m.s.phase, g.m.s.winner, g.m.s.score),
        (Phase::Result, 1, [1, 0])
    );
    assert_eq!(g.m.s.riders[0].kos, 1);
    assert_eq!(g.m.s.riders[1].killer, 1);
    g.advance(534);
    assert_eq!(g.m.s.phase, Phase::Freeze);
    assert!(g.m.s.riders.iter().all(|r| r.alive));
    assert_eq!(g.m.s.score, [1, 0]);
    g.seats.truncate(1);
    g.advance(1);
    assert_eq!(g.m.s.phase, Phase::Warmup);
    g.seats.clear();
    g.advance(1);
    assert!(g.m.s.objects.is_empty());
    assert_eq!(g.m.s.score, [0; 2]);
}

#[test]
fn one_movement_per_tick_bounded_carry_and_duplicate_edges() {
    let mut g = Game::live(Mode::Battle, 600.);
    let cmd = Input {
        seq: 3,
        round: g.m.s.round,
        press: 1,
        forward: 450.,
        ..Input::default()
    };
    g.seats[0].inputs = vec![
        cmd,
        cmd,
        Input {
            seq: 4,
            press: 0,
            ..cmd
        },
        Input {
            seq: 6,
            round: 0,
            ..cmd
        },
    ];
    // Two of them came together: one step each, in order.
    g.advance(1);
    assert_eq!(g.w.steps, 4);
    assert_eq!(g.m.s.riders[0].ack, 3);
    assert_eq!(g.m.s.riders[0].swing_ms, g.m.s.now_ms);
    g.advance(1);
    assert_eq!(g.w.steps, 6);
    assert_eq!(g.m.s.riders[0].ack, 4);
    g.advance(45);
    g.seats[0].inputs.push(cmd);
    g.advance(1);
    assert_eq!(g.m.s.riders[0].swing_ms, 0);
    assert_eq!(g.w.moves.iter().filter(|(_, c)| c.forward != 0.).count(), 8);
}

#[test]
fn melee_samples_front_reach_turn_cover_and_discontinuities() {
    for (distance, yaw, wall, weapon, hit) in [
        (92., 0., None, Weapon::Bat, true),
        (93., 0., None, Weapon::Bat, false),
        (130., 0., None, Weapon::Stick, true),
        (194., 0., None, Weapon::Lance, true),
        (70., 61., None, Weapon::Bat, false),
        (40., 85., None, Weapon::Bat, true),
        (15., 180., None, Weapon::Bat, true),
        (65., 0., Some(32.), Weapon::Bat, false),
    ] {
        let mut g = Game::live(Mode::Battle, distance);
        g.w.wall = wall;
        g.m.s.riders[0].weapon = weapon;
        g.m.s.riders[0].yaw = yaw;
        g.press(0, 1);
        g.advance(18);
        assert_eq!(!g.m.s.riders[1].alive, hit, "{distance}, {yaw}, {wall:?}");
    }
    let mut g = Game::live(Mode::Battle, 50.);
    g.m.s.riders[0].yaw = 180.;
    g.press(0, 1);
    g.advance(8);
    assert!(g.m.s.riders[1].alive);
    g.m.s.riders[0].yaw = 0.;
    g.advance(2);
    assert!(!g.m.s.riders[1].alive);
    let mut g = Game::live(Mode::Battle, 300.);
    g.press(0, 1);
    g.advance(8);
    g.w.warp = Some((2, [-300., 0., 0.]));
    g.advance(10);
    assert!(g.m.s.riders[1].alive);
}

#[test]
fn mixed_latency_visible_crossing_and_no_rewind_over_warp() {
    for warp in [false, true] {
        let mut g = Game::live(Mode::Battle, 60.);
        g.seats[0].rtt_ms = 300;
        g.seats[1].rtt_ms = 20;
        g.advance(20);
        g.m.s.riders[1].vel = [3500., 0., 0.];
        g.advance(12);
        g.press(0, 1);
        g.advance(1);
        if warp {
            g.w.warp = Some((2, [2000., 0., 0.]));
        }
        g.advance(16);
        assert_eq!(g.m.s.riders[1].alive, warp);
    }
}

#[test]
fn last_word_admits_pre_ko_only_and_scores_once() {
    for late in [false, true] {
        let mut g = Game::live(Mode::Battle, 65.);
        g.advance(25);
        g.seats[0].rtt_ms = 20;
        g.seats[1].rtt_ms = 300;
        g.press(0, 1);
        g.advance(8);
        let ko = g.m.s.riders[1].ko_ms;
        assert!(ko > 0);
        assert_eq!(g.m.s.phase, Phase::Live);
        g.advance(6);
        g.press(1, 1);
        g.seats[1].inputs[0].seen_ms = if late { ko + 15 } else { ko - 180 };
        g.advance(36);
        assert_eq!(g.m.s.phase, Phase::Result);
        assert_eq!(g.m.s.riders[0].alive, late);
        assert_eq!(g.m.s.score, [u16::from(late), 0]);
        assert_eq!(g.m.s.riders[1].kos, u16::from(!late));
    }
}

#[test]
fn command_gap_not_arrival_drives_toss_and_fire_power() {
    for (gap, hot) in [(17, false), (18, true), (27, true), (32, true), (33, false)] {
        let mut g = Game::new(Mode::Battle, 1, 0.);
        g.advance(1);
        g.m.s.riders[0].fires = 1;
        g.press(0, 2);
        let seq = g.seq + 1;
        g.advance(24);
        assert_eq!((g.m.s.riders[0].balls, g.m.s.riders[0].fires), (4, 0));
        g.press(0, 1);
        g.seats[0].inputs[0].seq = seq + gap;
        g.advance(13);
        let b = g.m.s.objects.iter().find(|o| o.kind == Kind::Fire).unwrap();
        assert_eq!(b.hot, hot, "gap={gap}");
        if hot {
            assert!((1365.0..=2211.).contains(&len(b.vel)));
        }
    }
}

#[test]
fn pickup_replacement_lance_scatter_gear_and_cover() {
    let mut g = Game::new(Mode::Battle, 1, 0.);
    g.w.stock = vec![
        (Kind::Fire, [30., 0., 0.]),
        (Kind::Stick, [25., 0., 0.]),
        (Kind::Lance, [200., 0., 0.]),
    ];
    g.w.wall = Some(12.);
    g.advance(40);
    assert_eq!(g.m.s.objects.len(), 3);
    g.w.wall = None;
    g.advance(1);
    let r = g.m.s.riders[0];
    assert_eq!((r.balls, r.fires, r.weapon), (5, 1, Weapon::Stick));
    g.w.warp = Some((1, [200., 0., 0.]));
    g.advance(1);
    let r = g.m.s.riders[0];
    assert_eq!((r.balls, r.fires, r.weapon), (0, 0, Weapon::Lance));
    assert_eq!(
        g.m.s
            .objects
            .iter()
            .filter(|b| b.state == Flight::Flying)
            .count(),
        5
    );
    assert_eq!(
        g.m.s
            .objects
            .iter()
            .filter(|b| b.kind == Kind::Stick)
            .count(),
        1
    );
}

#[test]
fn ball_parry_wait_dizzy_and_defended_return() {
    for defend in [false, true] {
        let mut g = Game::live(Mode::Battle, 420.);
        g.seats[1].rtt_ms = 300;
        g.press(0, 2);
        g.advance(27);
        g.press(0, 1);
        g.advance(13);
        let id = g.m.s.objects.iter().find(|o| o.hot).unwrap().id;
        for _ in 0..40 {
            if g.m.balls.iter().any(Ball::pending) {
                break;
            }
            g.advance(1);
        }
        assert!(g.m.balls.iter().any(Ball::pending));
        g.advance(10);
        assert_eq!(g.m.s.riders[1].dizzy_until, 0);
        if defend {
            g.press(1, 1);
        }
        g.advance(11);
        if defend {
            let b = g.m.s.objects.iter().find(|o| o.hot).unwrap();
            assert_ne!(b.id, id);
            assert_eq!((b.owner, b.hits, b.kind), (2, 1, Kind::Ball));
            assert!(b.vel[0] < -1800.);
        } else {
            assert!(g.m.s.riders[1].dizzy_until > g.m.s.now_ms + 2900);
            g.press(1, 1);
            g.seats[1].inputs[0].jump = true;
            g.advance(1);
            assert!(!g.w.moves.last().unwrap().1.jump);
            assert_eq!(g.m.s.riders[1].swing_ms, 0);
        }
    }
}

#[test]
fn bomb_windows_are_seconds_before_arrival() {
    for (hits, hot, grace, a, b) in [
        (0, false, 0., 0.38, -0.05),
        (0, false, 0.18, 0.38, -0.23),
        (10, false, 0.18, 0.23, 0.13),
        (100, true, 0.1, 0.205, 0.155),
    ] {
        let (e, l) = bomb_window(hits, hot, grace);
        assert!((e - a).abs() < 1e-6 && (l - b).abs() < 1e-6);
    }
}

#[test]
fn bomb_serve_clock_timeout_and_losing_side_serves() {
    let mut g = Game::new(Mode::Bomb, 2, 700.);
    g.advance(1);
    let b = g.m.bomb.obj;
    assert_eq!(b.state, Flight::Held);
    assert_eq!(b.deadline_ms, g.m.s.until_ms + 3000);
    assert!(g.m.s.riders.iter().all(|r| r.balls == 0));
    g.advance(399);
    assert_eq!(g.m.s.phase, Phase::Live);
    g.advance(1);
    assert_eq!(g.m.s.phase, Phase::Result);
    assert_eq!(g.m.s.winner, 2);
    assert!(!g.m.s.riders[0].alive);
    assert!(g.m.s.objects.iter().any(|b| b.kind == Kind::Stick));
    g.advance(534);
    assert_eq!(g.m.bomb.obj.target, 1);
}

#[test]
fn bomb_return_and_late_press_matrix() {
    for rtt in [0, 20, 80, 150, 250, 300, 350, 500] {
        let mut g = Game::live(Mode::Bomb, 850.);
        g.seats[1].rtt_ms = rtt;
        g.launch();
        g.wait_latch();
        let b = g.m.bomb.obj;
        g.advance((rtt / 15) as usize);
        g.press(1, 2);
        g.seats[1].inputs[0].seen_ms = b.since_ms;
        g.advance(6);
        let ret = g.m.bomb.obj;
        assert_eq!(
            (ret.state, ret.owner, ret.hits),
            (Flight::Flying, 2, 1),
            "{rtt}"
        );
        assert_ne!(ret.id, b.id);
        assert!(ret.vel[0] < -950.);
    }
    let mut g = Game::live(Mode::Bomb, 850.);
    g.seats[1].rtt_ms = 300;
    g.launch();
    g.wait_latch();
    let at = g.m.bomb.obj.since_ms;
    g.advance(31);
    g.press(1, 1);
    g.seats[1].inputs[0].seen_ms = at + 180;
    g.advance(30);
    assert_eq!(g.m.s.phase, Phase::Result);
    assert_eq!(g.m.s.score, [1, 0]);
}

/// Half a circle: where you look as you click or as the bat gets there.
#[test]
fn the_bomb_only_has_to_be_in_front_of_you() {
    // It comes from where 180 degrees looks.
    for (click, then, hit) in [
        (180., 180., true),
        (100., 100., true),
        (260., 260., true),
        (80., 80., false),
        (0., 0., false),
        (280., 280., false),
        // Turned towards it, or away from it, during the swing.
        (0., 180., true),
        (180., 0., true),
    ] {
        for close in [false, true] {
            let mut g = Game::live(Mode::Bomb, 1600.);
            g.launch();
            let far = |g: &Game| len(sub(g.m.bomb.obj.pos, chest(g.m.s.riders[1])));
            // At arm's length, or so late that it is on top of you already.
            while far(&g) > if close { 45. } else { 330. } {
                g.advance(1);
            }
            g.press(1, 1);
            g.seats[1].inputs[0].yaw = click;
            g.advance(1);
            for _ in 0..30 {
                g.press(1, 0);
                g.seats[1].inputs[0].yaw = then;
                g.advance(1);
                if g.m.bomb.obj.owner == 2 {
                    break;
                }
            }
            let back = g.m.bomb.obj.owner == 2 && g.m.bomb.obj.hits == 1;
            assert_eq!(back, hit, "click {click}, then {then}, close {close}");
        }
    }
}
#[test]
fn click_with_your_back_to_it_and_miss_lock() {
    let mut g = Game::live(Mode::Bomb, 1600.);
    g.launch();
    g.advance(12);
    g.press(1, 1);
    g.advance(27);
    let r = g.m.s.riders[1];
    assert_eq!(r.ready_ms, r.swing_ms + 1380);
    g.press(1, 1);
    g.advance(1);
    assert_eq!(g.m.s.riders[1].ready_ms, r.ready_ms);
    g.wait_latch();
    g.press(1, 1);
    g.seats[1].inputs[0].yaw = 0.;
    g.advance(1);
    g.press(1, 0);
    g.seats[1].inputs[0].yaw = 0.;
    g.advance(32);
    assert_eq!(g.m.s.score, [1, 0]);
}

#[test]
fn bomb_stun_immunity_holder_and_warmup_respawn() {
    let mut g = Game::live(Mode::Bomb, 60.);
    g.press(1, 2);
    g.advance(20);
    assert_eq!(g.m.s.riders[0].dizzy_until, 0);
    assert_eq!(g.m.s.riders[1].ready_ms, g.m.s.riders[1].swing_ms + 650);
    let mut g = Game::new(Mode::Bomb, 1, 0.);
    g.advance(1);
    let life = g.m.s.riders[0].life;
    g.advance(200);
    assert!(!g.m.s.riders[0].alive);
    g.advance(200);
    assert!(g.m.s.riders[0].alive);
    assert_ne!(g.m.s.riders[0].life, life);
    assert_eq!(g.m.s.score, [0, 0]);
    g.launch();
    g.advance(79);
    assert_eq!(g.m.bomb.obj.target, 0);
    g.advance(20);
    assert_eq!(g.m.bomb.obj.target, 1);
}

#[test]
fn bomb_sending_side_super_and_no_chase_speed_banked() {
    let mut g = Game::new(Mode::Bomb, 3, 900.);
    g.advance(201);
    // Third seat on red, in the serve's path. A teammate can boost it but
    // cannot intercept it with their body or chain a second fiery return.
    g.m.s.riders[2].pos = [250., 0., 0.];
    g.launch();
    g.advance(5);
    assert_eq!(g.m.bomb.obj.target, 2);
    g.press(2, 1);
    g.seats[2].inputs[0].yaw = 180.;
    g.advance(1);
    g.press(2, 0);
    g.seats[2].inputs[0].yaw = 0.;
    g.advance(6);
    let b = g.m.bomb.obj;
    assert!(b.hot);
    assert_eq!((b.owner, b.target, b.hits), (3, 2, 1));
    assert!((1200.0..1210.).contains(&len(b.vel)));
    g.wait_latch();
    g.press(1, 1);
    g.advance(5);
    let ret = g.m.bomb.obj;
    assert_eq!(ret.hits, 2);
    assert!(!ret.hot);
    assert!((len(ret.vel) - 960.).abs() < 1.);
}

#[test]
fn bomb_disconnects_unwind_holder_and_latched_victim() {
    let mut g = Game::new(Mode::Bomb, 4, 500.);
    g.advance(201);
    g.seats.remove(0);
    g.advance(1);
    assert_eq!(g.m.bomb.obj.state, Flight::Held);
    assert_eq!(g.m.bomb.obj.target, 2);
    g.press(0, 1);
    g.advance(5);
    g.wait_latch();
    assert_eq!(g.m.bomb.obj.target, 3);
    g.seats.remove(1);
    g.advance(1);
    assert_eq!(g.m.s.phase, Phase::Result);
    assert_eq!(g.m.s.score, [0, 1]);
    assert_eq!(g.m.s.riders[0].kos, 0);
}

#[test]
fn bomb_non_target_swept_hit_and_stun_immunity_expires() {
    let mut g = Game::new(Mode::Bomb, 4, 600.);
    g.advance(201);
    g.launch();
    g.advance(13);
    assert_eq!(g.m.bomb.obj.target, 2);
    let o = g.m.bomb.obj.pos;
    g.m.s.riders[3].pos = [o[0] + 22., 55., 0.];
    g.m.s.riders[3].vel = [0., -2500., 0.];
    g.advance(2);
    assert!(g.m.bomb.latched());
    assert_eq!(g.m.bomb.obj.target, 4);
    g.m.s.riders[3].vel = [0.; 3];
    g.advance(24);
    assert!(!g.m.s.riders[3].alive);
    assert_eq!(g.m.bomb.obj.owner, 1);
    g.m.s.riders[2].pos = [545., 0., 0.];
    g.press(2, 1);
    g.advance(8);
    let dizzy = g.m.s.riders[1].dizzy_until;
    assert_eq!(dizzy, g.m.s.now_ms + 3000);
    assert_eq!(g.m.s.riders[2].hit_ms, g.m.s.now_ms);
    // Elapse a full stun while keeping the server eligible to serve.
    g.m.bomb.obj.deadline_ms += 6000;
    g.advance(206);
    g.press(2, 1);
    g.advance(20);
    assert_eq!(g.m.s.riders[1].dizzy_until, 0);
    g.advance(80);
    g.press(2, 1);
    g.advance(10);
    assert!(g.m.s.riders[1].dizzy_until > g.m.s.now_ms);
}

#[test]
fn bomb_wall_reflects_then_unreturned_flight_is_bounded() {
    let mut g = Game::live(Mode::Bomb, 700.);
    g.w.wall = Some(178.);
    g.launch();
    g.advance(12);
    let b = g.m.bomb.obj;
    assert!(b.vel[0] < -650. && b.vel[0] > -700.);
    assert!(b.pos[0] < 171.);
    g.advance(160);
    assert_eq!(g.m.s.phase, Phase::Live);
    g.advance(2900);
    assert!(g.m.s.riders[0].kos > 0);
}

#[test]
fn ground_chip_missed_toss_and_pool_cap() {
    let mut g = Game::new(Mode::Battle, 1, 0.);
    g.w.stock = vec![(Kind::Ball, [38., 0., 0.])];
    g.advance(1);
    g.m.s.riders[0].pitch = 53.;
    g.press(0, 1);
    g.advance(14);
    let b = g.m.s.objects[0];
    assert!(b.hot);
    assert!(b.vel[0] > 800. && b.vel[2] > 0.);
    g.advance(32);
    g.press(0, 2);
    g.advance(65);
    assert_eq!(g.m.s.riders[0].toss_ms, 0);
    assert!(g.m.s.objects.iter().all(|o| o.state != Flight::Toss));
    let mut g = Game::new(Mode::Battle, 20, 0.);
    g.w.stock = vec![(Kind::Ball, [200., 0., 0.]); 250];
    g.advance(201);
    g.press(0, 2);
    g.advance(1);
    assert_eq!(g.m.s.riders.len(), LIMIT);
    assert_eq!(g.m.s.objects.len(), 192);
    assert_eq!((g.m.s.riders[0].balls, g.m.s.riders[0].toss_ms), (5, 0));
}

#[test]
fn timeout_scores_survivors_and_carries_only_survivor_upgrades() {
    let mut g = Game::new(Mode::Battle, 3, 500.);
    g.advance(201);
    g.m.s.riders[2].weapon = Weapon::Lance;
    g.m.s.until_ms = g.m.s.now_ms + STEP_MS;
    g.advance(1);
    assert_eq!((g.m.s.phase, g.m.s.winner), (Phase::Result, 1));
    g.advance(534);
    assert_eq!(
        (g.m.s.riders[2].weapon, g.m.s.riders[2].balls),
        (Weapon::Lance, 0)
    );
    let mut g = Game::live(Mode::Battle, 500.);
    g.advance(20_000);
    assert_eq!(g.m.s.phase, Phase::Result);
    assert_eq!(g.m.s.winner, 0);
}

#[test]
fn predicted_and_authoritative_edges_match_and_recovery_gates_repeats() {
    for (mode, press) in [
        (Mode::Battle, 1),
        (Mode::Battle, 2),
        (Mode::Bomb, 1),
        (Mode::Bomb, 2),
    ] {
        let mut g = Game::live(mode, 500.);
        let mut predicted = g.m.s.riders[0];
        predict_action(&mut predicted, mode, press, g.m.s.now_ms + STEP_MS);
        g.press(0, press);
        g.advance(1);
        let r = g.m.s.riders[0];
        assert_eq!(
            (
                predicted.swing_side,
                predicted.swing_ms,
                predicted.toss_ms,
                predicted.balls
            ),
            (r.swing_side, r.swing_ms, r.toss_ms, r.balls)
        );
        predict_action(&mut predicted, mode, press, g.m.s.now_ms + 100);
        assert_eq!(
            (predicted.swing_ms, predicted.toss_ms, predicted.balls),
            (r.swing_ms, r.toss_ms, r.balls)
        );
    }
}

#[test]
fn duplicate_seats_and_duplicate_commands_never_buy_an_extra_step() {
    let mut g = Game::live(Mode::Battle, 600.);
    let steps = g.w.steps;
    g.press(0, 2);
    let toss = g.seats[0].inputs[0];
    let swing = Input {
        seq: toss.seq + 27,
        press: 1,
        ..toss
    };
    g.seats[0].inputs.extend([swing, toss, swing]);
    g.seats.push(g.seats[0].clone());
    g.advance(1);
    assert_eq!(g.w.steps - steps, 2);
    assert_eq!(g.m.s.riders[0].ack, toss.seq);
    assert_eq!(g.m.s.riders[0].balls, 4);
    g.advance(1);
    assert_eq!(g.w.steps - steps, 4);
    assert_eq!(g.m.s.riders[0].ack, swing.seq);
    g.advance(12);
    assert_eq!(g.m.s.objects.iter().filter(|o| o.hot).count(), 1);
}

#[test]
fn movement_warp_cuts_toss_and_old_click_history() {
    let mut g = Game::live(Mode::Battle, 600.);
    g.press(0, 2);
    g.advance(8);
    let before = g.m.s.now_ms;
    g.w.warp = Some((1, [560., 0., 0.]));
    g.advance(1);
    assert_eq!(g.m.s.riders[0].toss_ms, 0);
    let b =
        g.m.s
            .objects
            .iter()
            .find(|o| o.state == Flight::Flying)
            .unwrap();
    assert!(b.pos[0] < 100.);
    g.press(0, 1);
    g.seats[0].inputs[0].seen_ms = before;
    g.advance(20);
    assert!(g.m.s.riders[1].alive);
}

#[test]
fn deterministic_matches_through_batched_loss_warp_and_reconnect() {
    for mode in Mode::BOTH {
        let mut a = Game::new(mode, 12, 500.);
        let mut b = Game::new(mode, 12, 500.);
        for n in 1..2200 {
            if n == 455 {
                a.seats.remove(0);
            }
            if n == 750 {
                a.seats.push(Seat {
                    id: 13,
                    ..Seat::default()
                });
            }
            if n == 930 {
                a.w.warp = Some((3, [240., 180., 0.]));
                b.w.warp = a.w.warp;
            }
            for (i, seat) in a.seats.iter_mut().enumerate() {
                seat.rtt_ms = (i * 40) as u32;
                if (n + seat.id) % 13 == 2 {
                    continue;
                }
                let cmd = Input {
                    seq: n,
                    round: a.m.s.round,
                    seen_ms: a.m.s.now_ms.saturating_sub(seat.rtt_ms),
                    yaw: if seat.id % 2 == 1 { 0. } else { 180. },
                    press: match (n + seat.id * 9) % 105 {
                        0 => 2,
                        27 => 1,
                        _ => 0,
                    },
                    ..Input::default()
                };
                seat.inputs.extend([cmd, cmd]);
            }
            b.seats.clone_from(&a.seats);
            a.advance(1);
            b.advance(1);
            assert_eq!(a.m.s, b.m.s);
            assert!(
                a.m.s
                    .riders
                    .iter()
                    .all(|r| r.fires <= r.balls && r.balls <= CAP)
            );
            assert!(a.m.s.objects.len() <= 193);
        }
    }
}

#[test]
fn knockout_carries_the_launch_deaths_and_pickup_time() {
    let mut g = Game::live(Mode::Battle, 50.);
    g.seats[1].rtt_ms = 120;
    g.press(0, 1);
    g.advance(12);
    let r = g.m.s.riders[1];
    assert!(!r.alive && r.ko_ms > 0);
    assert_eq!((r.deaths, r.ping, r.killer), (1, 120, 1));
    // Hit by the barrel: on, up, and to the left on a forehand.
    assert!(r.launch[0] > 250. && r.launch[1] > 100. && r.launch[2] > 250.);
    assert_eq!((r.blow.cause, r.blow.dizzy), (Cause::Bat, false));
    assert!(r.blow.spot[0] < 0. && r.blow.spot[2] > 20. && r.blow.wait > 0);
    assert_eq!(g.m.s.riders[0].launch, [0.; 3]);
    // The count survives the next round; the body does not.
    g.advance(600);
    let r = g.m.s.riders[1];
    assert!(r.alive);
    assert_eq!((r.deaths, r.launch), (1, [0.; 3]));
    let mut g = Game::new(Mode::Battle, 1, 0.);
    g.w.stock = vec![(Kind::Fire, [0.; 3])];
    g.advance(40);
    assert_eq!(g.m.s.riders[0].fires, 1);
    assert!(g.m.s.riders[0].pickup_ms > 0);
}

/// Throw a ball up and hit it `off` degrees beside somebody who runs across
/// at `run` units/s with their back to you. Its speed, and whether it hit.
fn pitched(kind: Kind, distance: f32, off: f32, run: f32) -> (f32, bool) {
    let mut g = Game::live(Mode::Battle, distance);
    g.m.s.riders[0].fires = u8::from(kind == Kind::Fire);
    g.m.s.riders[1].yaw = 0.;
    g.m.s.riders[1].vel = [0., run, 0.];
    // At where a runner is once the bat meets the ball, and ahead of them.
    let lead = (run * 0.585).atan2(distance).to_degrees() + (run / 1700.).asin().to_degrees();
    g.m.s.riders[0].yaw = lead + off;
    g.press(0, 2);
    g.advance(27);
    g.press(0, 1);
    let mut speed = 0f32;
    for _ in 0..160 {
        g.advance(1);
        g.m.s.riders[1].yaw = 0.;
        if let Some(o) = g.m.s.objects.iter().find(|o| o.hot) {
            speed = speed.max(o.vel[0].hypot(o.vel[1]));
            assert_eq!(o.kind, kind);
        }
        if g.m.s.riders[1].dizzy_until > 0 {
            return (speed, true);
        }
    }
    (speed, false)
}
#[test]
fn a_hit_ball_curves_onto_them_and_a_fireball_faster_and_harder() {
    for run in [0., 400.] {
        for side in [-1., 1.] {
            assert!(pitched(Kind::Ball, 1000., 14. * side, run).1);
            // Too far off for a baseball, not for a fireball; neither turns round.
            assert!(!pitched(Kind::Ball, 1000., 20. * side, run).1);
            assert!(pitched(Kind::Fire, 1000., 20. * side, run).1);
            assert!(!pitched(Kind::Fire, 1000., 40. * side, run).1);
        }
    }
    let speed = |kind| pitched(kind, 2000., 90., 0.).0;
    let times = speed(Kind::Fire) / speed(Kind::Ball);
    assert!((1.28..1.32).contains(&times), "{times}");
}
#[test]
fn a_ball_is_yours_once_you_touch_a_box_of_32_by_32_by_64() {
    for kind in [Kind::Ball, Kind::Fire] {
        let [lo, hi] = pickup(kind);
        assert_eq!(sub(hi, lo), [32., 32., 64.]);
    }
    let taken = |at: V| {
        let mut g = Game::new(Mode::Battle, 1, 0.);
        g.w.stock = vec![(Kind::Ball, [500., 0., 0.])];
        g.advance(1);
        g.m.s.riders[0].balls = 0;
        let ball = g.m.s.objects[0].pos;
        g.m.s.riders[0].pos = add(ball, at);
        g.advance(60);
        g.m.s.riders[0].balls == 1
    };
    // 16 of the ball's and 16 of yours.
    for (at, yours) in [
        ([31., 0., 0.], true),
        ([-31., 31., 0.], true),
        ([33., 0., 0.], false),
        ([0., -33., 0.], false),
        ([0., 0., 60.], true),
        ([0., 0., 61.], false),
    ] {
        assert_eq!(taken(at), yours, "{at:?}");
    }
}
#[test]
#[ignore = "prints how far off an aim may be"]
fn aim_table() {
    for kind in [Kind::Ball, Kind::Fire] {
        for distance in [300., 600., 1000., 1600.] {
            for run in [0., 400.] {
                let reach = |sign: f32| {
                    (0..80)
                        .map(|n| n as f32 * 0.5)
                        .take_while(|a| pitched(kind, distance, sign * a, run).1)
                        .count() as f32
                        * 0.5
                };
                let (speed, _) = pitched(kind, distance, 0., run);
                println!(
                    "{kind:?} {distance} run {run}: -{} +{} at {speed}",
                    reach(-1.),
                    reach(1.)
                );
            }
        }
    }
}

/// Without any travel time a player's picture can be a few ms ahead of the
/// match. Their click is as good as anybody's.
#[test]
fn a_click_from_a_clock_that_runs_ahead_still_counts() {
    for ahead in [0, 1, 14, 30, 60] {
        let mut g = Game::live(Mode::Bomb, 900.);
        g.press(0, 1);
        g.seats[0].inputs[0].seen_ms = g.m.s.now_ms + STEP_MS + ahead;
        g.advance(1);
        assert_eq!(g.m.s.riders[0].swing_ms, g.m.s.now_ms, "{ahead} ms ahead");
    }
}
/// The next swing is clicked the moment the last one is over on that
/// player's screen. That it travelled less than the one before is not theirs.
#[test]
fn the_next_swing_is_not_lost_to_a_quicker_trip() {
    for (first, second) in [(0, 0), (15, 0), (30, 0), (45, 0), (30, 15), (0, 45)] {
        let mut g = Game::live(Mode::Bomb, 900.);
        for s in &mut g.seats {
            s.rtt_ms = 60;
        }
        // A frame of the match every 15 ms; `first` and `second` ms to travel.
        let click = g.m.s.now_ms + STEP_MS;
        let mut due = vec![(click + first, click), (click + 660 + second, click + 660)];
        let mut swings = vec![];
        while !due.is_empty() {
            if g.m.s.now_ms + STEP_MS >= due[0].0 {
                g.press(0, 1);
                g.seats[0].inputs[0].seen_ms = due.remove(0).1;
            }
            g.advance(1);
            swings.push(g.m.s.riders[0].swing_ms);
        }
        swings.dedup();
        let swings = swings.into_iter().filter(|&ms| ms != 0).count();
        assert_eq!(swings, 2, "{first} ms, then {second} ms on the way");
    }
    // Not sooner than that, whatever is claimed.
    let mut g = Game::live(Mode::Bomb, 900.);
    g.press(0, 1);
    g.advance(1);
    let first = g.m.s.riders[0].swing_ms;
    g.advance(38);
    g.press(0, 1);
    g.advance(1);
    assert!(g.m.s.now_ms < first + 600 && g.m.s.riders[0].swing_ms == first);
}

/// Whatever was thrown, dropped or still in the air, a round begins with what
/// belongs on the map and nothing else.
#[test]
fn every_round_begins_with_a_clean_map() {
    let stock = vec![
        (Kind::Ball, [0., 900., 20.]),
        (Kind::Fire, [0., 1100., 20.]),
        (Kind::Stick, [0., 1300., 20.]),
    ];
    let mut g = Game::new(Mode::Battle, 2, 500.);
    g.w.stock = stock.clone();
    g.advance(201);
    assert_eq!(g.m.s.phase, Phase::Live);
    let fresh = |m: &Match| {
        m.s.objects
            .iter()
            .map(|o| (o.kind, o.state, o.pos, o.owner, o.target, o.hot))
            .collect::<Vec<_>>()
    };
    let first = fresh(&g.m);
    assert_eq!(first.len(), stock.len());
    for round in 0..4 {
        // A stick and a lance are dropped, one ball flies, one rolls away.
        g.m.s.riders[0].weapon = if round % 2 == 0 {
            Weapon::Stick
        } else {
            Weapon::Lance
        };
        g.press(1, 2);
        g.advance(4);
        g.m.ball(
            Kind::Fire,
            Flight::Flying,
            [60., 2000., 90.],
            [900., 0., 300.],
        );
        g.m.ball(Kind::Ball, Flight::Rest, [90., 2100., 4.], [0.; 3]);
        g.m.s.riders[0].dizzy_until = g.m.s.now_ms + 60_000;
        let old = g.m.s.round;
        let hit = blow::Hit {
            blow: Blow::default(),
            launch: [200., 0., 200.],
            way: [1., 0., 0.],
        };
        g.m.knockout(&g.w, 0, 2, hit);
        g.advance(2);
        assert!(fresh(&g.m).len() > first.len() + 1, "{:?}", fresh(&g.m));
        while g.m.s.round == old {
            g.advance(1);
        }
        assert_eq!(fresh(&g.m), first, "round {round}");
        for r in &g.m.s.riders {
            assert!(r.alive && r.dizzy_until == 0 && r.toss_ms == 0 && r.swing_ms == 0);
        }
        while g.m.s.phase != Phase::Live {
            g.advance(1);
        }
    }
    // And the bomb: one, in somebody's hands, however the last one ended.
    let mut g = Game::live(Mode::Bomb, 700.);
    for _ in 0..3 {
        let holder = g.m.bomb.obj.target as usize - 1;
        g.press(holder, 1);
        g.advance(8);
        assert_eq!(g.m.bomb.obj.state, Flight::Flying);
        let (old, now) = (g.m.s.round, g.m.s.now_ms);
        while g.m.s.round == old {
            g.advance(1);
            assert!(g.m.s.now_ms < now + 90_000);
        }
        let [o] = g.m.s.objects[..] else {
            panic!("{:?}", g.m.s.objects)
        };
        assert!(o.kind == Kind::Bomb && o.state == Flight::Held && o.hits == 0);
        while g.m.s.phase != Phase::Live {
            g.advance(1);
        }
    }
}

fn fell() -> blow::Hit {
    blow::Hit {
        blow: Blow::default(),
        launch: [0.; 3],
        way: [1., 0., 0.],
    }
}

/// Nobody is held between the last knockout and the next round: not while the
/// loser may still have the last word, and not while the result is shown.
#[test]
fn survivors_move_and_swing_until_the_next_round_but_hurt_nobody() {
    for mode in Mode::BOTH {
        let mut g = Game::new(mode, 4, 65.);
        g.advance(201);
        assert_eq!(g.m.s.phase, Phase::Live);
        // Two against two; both of the second team go at once.
        g.seats[1].rtt_ms = 300;
        g.advance(1);
        for i in [1, 3] {
            g.m.knockout(&g.w, i, 1, fell());
        }
        let mut waited = false;
        for n in 0..540 {
            if n % 60 == 20 {
                g.press(0, 1);
                g.seats[0].inputs[0].forward = 450.;
            }
            g.m.s.riders[0].vel = [300., 0., 0.];
            let (before, moves, round) = (g.m.s.riders[0].pos, g.w.moves.len(), g.m.s.round);
            g.advance(1);
            if g.m.s.round != round {
                assert!(n > 530, "{n}");
                assert_eq!(waited, mode == Mode::Battle, "the last word");
                break;
            }
            waited |= g.m.s.phase == Phase::Live;
            let r = g.m.s.riders[0];
            assert!(r.pos[0] > before[0] + 4., "{mode:?} held at {n}");
            assert_eq!(g.w.moves.len() - moves, 2, "both survivors move");
            if [10, 40].contains(&(n % 60)) {
                assert_eq!(r.swing_ms != 0, n % 60 == 40, "{n}");
            }
            assert!(g.m.s.riders[2].alive && g.m.s.riders[2].dizzy_until == 0);
        }
        assert_eq!(g.m.s.riders[0].kos, 2);
    }
}

#[test]
fn what_flies_lands_after_the_round_and_a_dropped_stick_can_be_had() {
    let mut g = Game::new(Mode::Battle, 4, 900.);
    g.advance(201);
    let at = g.m.s.riders[2].pos;
    let b = g.m.ball(
        Kind::Ball,
        Flight::Flying,
        add(at, [-400., 0., 60.]),
        [900., 0., 0.],
    );
    let b = b.unwrap();
    (b.obj.hot, b.obj.owner, b.obj.target) = (true, 2, 3);
    b.obj.deadline_ms = u32::MAX;
    let ball = b.obj.id;
    g.m.ball(Kind::Stick, Flight::Rest, add(at, [0., 0., 2.]), [0.; 3]);
    for i in [1, 3] {
        g.m.knockout(&g.w, i, 1, fell());
    }
    g.advance(60);
    let r = g.m.s.riders[2];
    assert_eq!(g.m.s.phase, Phase::Result);
    assert_eq!((r.dizzy_until, r.weapon), (0, Weapon::Stick));
    let b = g.m.s.objects.iter().find(|o| o.id == ball).unwrap();
    assert!(
        b.pos[2] < 30. && b.pos[0] > at[0],
        "hangs in the air: {b:?}"
    );
    // And kept for the next round.
    g.advance(480);
    assert_eq!(g.m.s.phase, Phase::Freeze);
    assert_eq!(g.m.s.riders[2].weapon, Weapon::Stick);
}
