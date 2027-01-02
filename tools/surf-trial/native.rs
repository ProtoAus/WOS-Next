// SPDX-License-Identifier: GPL-2.0-or-later
//! Synthetic device events through the desktop scheduler. No live input,
//! demo-derived steering, saved configuration or submission recorder.
use super::*;
use crate::play::{Cmd, MOVER, Player, record};
use std::{fmt::Write, fs, path::Path};
use wosnext::commands::{Input as Command, Map};

const NS: u64 = 1_000_000;
const LEVEL: &str = "surf_garden";

#[path = "paired.rs"]
mod paired;

// Keep the timing samples independent of SDL's device state and FFI buffers.
#[derive(Clone, Copy)]
struct Sample(u64, i32, &'static str, i32, f32, f32);

impl Sample {
    fn event(self) -> Event {
        let Self(ms, kind, name, key, dx, dy) = self;
        let mut e = Event::sample(ms * NS, kind, name);
        (e.key, e.dx, e.dy) = (key, dx, dy);
        e
    }
}

struct Case {
    name: &'static str,
    initial: Player,
    ticks: u64,
    events: Vec<Sample>,
}

fn cases() -> Vec<Case> {
    let key = |ms, down, name| Sample(ms, if down { 2 } else { 3 }, name, 0, 0., 0.);
    let motion = |ms, kind, key, dx, dy| Sample(ms, kind, "", key, dx, dy);
    let air = Player {
        pos: [-15728., 4704., 3216.],
        eye: 64.,
        ..Player::default()
    };
    vec![
        Case {
            name: "air",
            initial: Player {
                pos: [-14900., 13200., 3180.],
                vel: [0., -1850., 0.],
                yaw: 179.98,
                ..air
            },
            ticks: 12,
            events: vec![
                key(1, true, "W"),
                motion(2, 5, 0, -1., 1.),
                motion(15, 5, 0, 2., -3.),
                key(32, true, "D"),
                key(52, false, "D"),
                key(53, true, "Shift"),
                key(65, false, "W"),
                key(72, true, "S"),
                key(93, false, "Shift"),
                key(101, false, "S"),
                key(108, true, "W"),
                key(110, false, "W"),
                key(121, true, "D"),
                key(149, false, "D"),
                motion(151, 5, 0, -6., 2.),
                key(157, true, "W"),
            ],
        },
        Case {
            name: "contact",
            initial: Player { yaw: 27.35, ..air },
            ticks: 160,
            events: vec![
                key(2, true, "W"),
                key(135, true, "D"),
                key(182, false, "W"),
                key(201, true, "Q"),
                key(280, false, "Q"),
                key(377, false, "D"),
                motion(423, 8, 0, 0., 1.),
                key(442, true, "A"),
                key(475, true, "Ctrl"),
                key(618, false, "Ctrl"),
                key(688, false, "A"),
                key(732, true, "W"),
                key(971, true, "Space"),
                key(1750, false, "Space"),
            ],
        },
        Case {
            name: "warp",
            initial: Player {
                pos: [-11635.538, 13000.277, 2806.9285],
                vel: [874.75, -350.1, -58.],
                eye: 47.,
                ducked: 1,
                yaw: -17.125,
                ..air
            },
            ticks: 64,
            events: vec![
                key(1, true, "Ctrl"),
                key(16, true, "W"),
                key(250, false, "Ctrl"),
            ],
        },
        Case {
            name: "sweep",
            initial: Player {
                pos: [-14639.625, 13241.5, 3195.25],
                vel: [-637.25, 923.125, -9.75],
                yaw: -177.946,
                pitch: 12.348,
                ..air
            },
            ticks: 28,
            events: vec![
                motion(1, 11, 1, -19637., 0.),
                motion(2, 11, 0, 12802., 0.),
                motion(3, 11, 2, 23321., 0.),
                motion(7, 11, 3, -12758., 0.),
                motion(41, 5, 0, -11., 5.),
                motion(50, 11, 0, 8671., 0.),
                motion(74, 11, 1, 0., 0.),
                motion(75, 11, 0, -13147., 0.),
                motion(127, 11, 2, -22721., 0.),
                motion(170, 11, 1, 11321., 0.),
                motion(211, 11, 3, 27021., 0.),
                motion(302, 5, 0, 175., -127.),
                motion(317, 11, 0, -19329., 0.),
                motion(386, 11, 1, -23801., 0.),
            ],
        },
        Case {
            name: "landing",
            initial: Player {
                pos: [-15708.25, 4755.625, 3172.125],
                vel: [-19.25, -80.25, -130.75],
                yaw: 91.0053,
                ..air
            },
            ticks: 112,
            events: vec![
                motion(2, 11, 0, 9763., 0.),
                motion(2, 11, 1, 21107., 0.),
                motion(26, 11, 2, -30531., 0.),
                motion(29, 5, 0, 1., 3.),
                motion(86, 11, 0, -13606., 0.),
                motion(270, 11, 1, -17481., 0.),
                motion(383, 11, 0, -22364., 0.),
                motion(487, 11, 2, 0., 0.),
                motion(514, 12, 0, 0., 0.),
                motion(602, 13, 0, 0., 0.),
                motion(823, 5, 0, 173., 2.),
                motion(1100, 11, 0, 0., 0.),
                motion(1152, 11, 1, -7537., 0.),
                motion(1319, 11, 3, -14503., 0.),
                motion(1357, 11, 0, 18109., 0.),
                motion(1501, 11, 1, -12183., 0.),
            ],
        },
        Case {
            name: "stick",
            initial: air,
            ticks: 60,
            events: vec![
                motion(2, 11, 0, 12672., 0.),
                motion(5, 11, 1, -16930., 0.),
                motion(16, 11, 2, 12345., 0.),
                motion(31, 11, 3, -11663., 0.),
                key(113, true, "A"),
                key(152, false, "A"),
                motion(300, 12, 0, 0., 0.),
                motion(410, 13, 0, 0., 0.),
                motion(431, 9, 0, 0., 0.),
                motion(462, 10, 0, 0., 0.),
                motion(477, 11, 0, 0., 0.),
                motion(478, 11, 1, 0., 0.),
                motion(499, 11, 1, -23543., 0.),
            ],
        },
    ]
}

fn reset(g: &mut Game, initial: Player) {
    let duck = initial.ducked as f32;
    let mut carried = [0.; 14];
    carried[0] = 1.; // full grip; no buttons pending
    carried[1] = 2. * duck;
    carried[3] = duck;
    carried[10] = 32767.; // MOVER_LANDING_TICKS_MAX: not recently landed
    assert!(record::start(&initial, &carried));
    g.player = initial;
    g.prev = initial;
    g.gamepad = Gamepad::default();
    g.ticks = 0;
}

fn capture(g: &mut Game, case: &Case, fps: u64) -> Vec<(Command, Player)> {
    reset(g, case.initial);
    let mut c = Console::new(LEVEL, true);
    c.run("sensitivity 2;m_yaw 0.022;m_pitch 0.022;run_prestrafe 0");
    let mut input = Input::new(0);
    let mut events = case.events.iter().copied().map(Sample::event).peekable();
    let mut frames = Vec::new();
    let end = case.ticks * 15 * NS;
    for frame in 1.. {
        let now = (frame * 1_000_000_000 / fps).min(end);
        input.poll(|| events.next_if(|e| e.timestamp <= now));
        let batch = input.frame(now, &mut c, g, false, |g, c| {
            // A trigger can replace both player and render view in this tick.
            let view = g.tick_with_view(c).expect("live input");
            assert_eq!(g.cmd.version, 25);
            let cmd = Command::capture(view, &g.cmd).unwrap();
            frames.push((cmd, g.player));
            true
        });
        assert_eq!(batch.ticks, batch.states);
        if now == end {
            break;
        }
    }
    assert!(events.next().is_none());
    assert_eq!(frames.len() as u64, case.ticks);
    frames
}

fn state(out: &mut String, i: usize, p: Player) {
    let [x, y, z] = p.pos;
    let [a, b, c] = p.vel;
    writeln!(
        out,
        "{i}\t{x}\t{y}\t{z}\t{a}\t{b}\t{c}\t{}\t{}",
        p.grounded, p.ducked
    )
    .unwrap();
}

// Independent check for the two unobstructed, full-grip segments. Integrate
// in f64, without using a measured velocity or position after the initial seed.
// The projection is capped at 30; acceleration uses the full wish speed.
fn free_air(case: &Case, frames: &[(Command, Player)]) {
    let mut pos = case.initial.pos.map(f64::from);
    let mut vel = case.initial.vel.map(f64::from);
    for &(command, measured) in frames {
        let (mut p, mut c) = (Player::default(), Cmd::default());
        command.apply(&mut p, &mut c);
        let (sin, cos) = f64::from(p.yaw).to_radians().sin_cos();
        let (f, s) = (f64::from(c.forward), f64::from(c.side));
        let len = f.hypot(s);
        if len > 0. {
            let x = (cos * f + sin * s) / len;
            let y = (sin * f - cos * s) / len;
            let speed = len.min(if c.walk != 0 { 135.2 } else { 260. });
            let needed = speed.min(30.) - vel[0] * x - vel[1] * y;
            let gain = needed.clamp(0., 150. * speed * 0.015);
            vel[0] += gain * x;
            vel[1] += gain * y;
        }
        vel[2] -= 6.;
        for axis in 0..3 {
            pos[axis] += vel[axis] * 0.015;
        }
        vel[2] -= 6.;
        for axis in 0..3 {
            assert!((vel[axis] - f64::from(measured.vel[axis])).abs() < 0.001);
            assert!((pos[axis] - f64::from(measured.pos[axis])).abs() < 0.01);
        }
        assert_eq!(
            (measured.grounded, measured.ducked, measured.teleports),
            (0, 0, 0)
        );
    }
}

#[test]
#[ignore = "needs the pinned Garden BSP and exclusive mover access"]
fn trial_native_commands() -> crate::Result<()> {
    let _guard = MOVER.lock().unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let maps = if root.join("maps").is_dir() {
        root.join("maps")
    } else {
        root.join("../WOS-Client/ftesurf/maps")
    };
    let path = maps.join(format!("{LEVEL}.bsp"));
    let map = Map::named(LEVEL).unwrap();
    let bytes = fs::read(path)?;
    assert_eq!(wosnext::digest_hex(wosnext::digest(&bytes)), map.hash);
    let mut game = Game::spawn(crate::play::Spawn::prepare(bytes, None)?);
    if let Some(stem) = std::env::var_os("SURF_TEST_PAIR") {
        return paired::compare(&mut game, Path::new(&stem), map);
    }
    let output = std::env::var_os("SURF_TEST_OUT").map(std::path::PathBuf::from);
    if let Some(dir) = &output {
        fs::create_dir(dir)?;
    }
    for case in cases() {
        let frames = capture(&mut game, &case, 60);
        if matches!(case.name, "air" | "sweep") {
            free_air(&case, &frames);
        }
        if matches!(case.name, "landing" | "contact") {
            assert!(frames.iter().any(|(_, p)| p.grounded != 0));
        }
        for fps in [30, 144, 240] {
            let replay = capture(&mut game, &case, fps);
            for (i, (a, b)) in frames.iter().zip(&replay).enumerate() {
                assert_eq!(a, b, "{} at {fps} FPS, tick {}", case.name, i + 1);
            }
        }
        // Feed just the original commands, from one independent reset. Never
        // feed a later observed state or the post-teleport camera to the solver.
        reset(&mut game, case.initial);
        let rules = game.cmd;
        let mut commands = format!(
            "surf-cmd-v1\t{LEVEL}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            map.hash,
            rules.dt,
            rules.gravity,
            rules.airaccelerate,
            rules.accelerate,
            rules.friction,
            rules.stopspeed,
            rules.maxspeed,
            rules.maxvelocity
        );
        let mut states = format!("surf-state-v1\t{LEVEL}\t{}\n", map.hash);
        state(&mut states, 0, case.initial);
        for (i, (command, expected)) in frames.iter().enumerate() {
            let tick = i + 1;
            let mut c = rules;
            command.apply(&mut game.player, &mut c);
            writeln!(
                commands,
                "{tick}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                game.player.pitch, game.player.yaw, c.forward, c.side, c.up, c.jump, c.duck, c.walk
            )?;
            if case.name == "warp" && tick == 1 {
                assert_ne!(game.player.yaw, expected.yaw);
                assert_eq!(expected.teleports, 1);
            }
            game.step(c);
            assert_eq!(&game.player, expected, "{} tick {tick}", case.name);
            state(&mut states, tick, *expected);
        }
        paired::check(&mut game, &commands, &states, map)?;
        if let Some(dir) = &output {
            fs::write(dir.join(format!("{}.cmd.tsv", case.name)), commands)?;
            fs::write(dir.join(format!("{}.state.tsv", case.name)), states)?;
        }
    }
    Ok(())
}
