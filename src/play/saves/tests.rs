// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Game, LIMIT, Line, file, joined, line::POINTS};
use crate::{
    console::Console,
    course::{Attempt, Kind, display_tests::fixture},
    play::{MAP, MOVER, Player, Spawn},
    video::Event,
};
use std::{fs, path::PathBuf};

/// A folder of its own, gone at the end of the test.
struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("wosnext-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn pose() -> Player {
    Player {
        pos: [-2455.125, 0.1 + 0.2, 1e-7],
        vel: [1842.337_4, -12.5, -333.333_34],
        pitch: -12.25,
        yaw: 87.123_46,
        eye: 45.5,
        ducked: 1,
        ..Player::default()
    }
}
fn game(dir: &Folder) -> Game {
    let mut g = Game::spawn(Spawn::local(Player::default()));
    g.course = Some(fixture());
    g.noclip = false; // a view without a map starts in free flight
    g.saves.open("surf_test", Some(&dir.0));
    g
}
fn run(g: &mut Game, cmd: &str) -> Result<String, String> {
    let (cmd, args) = cmd.split_once(' ').unwrap_or((cmd, ""));
    g.save_command(cmd, args, false).map_err(|e| e.to_string())
}

#[test]
fn file_keeps_every_bit_and_refuses_damage() {
    let dir = Folder::new("file");
    let path = dir.0.join("0001.save");
    let mut line = Line::default();
    for i in 0..500 {
        line.fly([i as f32 * 10.1, 0., -(i as f32)], i == 200);
    }
    let run = "running 1 0 0 1 48.93 1 timing 40.5 12.25 -";
    let head = file::Head {
        created: 1_798_600_000,
        map_bytes: 77,
        player: pose(),
        noclip: false,
        attempt: Attempt::parse(run),
        ticks: line.ticks,
        ..Default::default()
    };
    file::write(&path, "surf_test", &head, &line).unwrap();
    let h = file::head(&path, "SURF_TEST").unwrap();
    let bits = |p: &Player| {
        [p.pos.as_slice(), &p.vel, &[p.pitch, p.yaw, p.eye]]
            .concat()
            .iter()
            .map(|x| x.to_bits())
            .collect::<Vec<_>>()
    };
    assert_eq!(bits(&h.player), bits(&head.player));
    assert_eq!((h.player.ducked, h.player.grounded), (1, 0));
    assert_eq!((h.created, h.map_bytes, h.ticks), (1_798_600_000, 77, 500));
    assert_eq!(h.attempt.unwrap().text(), run);
    assert_eq!(file::line(&path, "surf_test").unwrap(), line);
    assert!(file::head(&path, "surf_other").is_err());
    assert_eq!(
        fs::read_dir(&dir.0).unwrap().count(),
        1,
        "temporary file left"
    );

    // Cut anywhere, or changed anywhere in the text: an error, never a panic.
    let good = fs::read(&path).unwrap();
    for n in (0..good.len()).step_by(7) {
        fs::write(&path, &good[..n]).unwrap();
        assert!(file::line(&path, "surf_test").is_err(), "{n} bytes");
    }
    let head = good.windows(6).position(|w| w == b"\nline ").unwrap();
    let text = head + 1 + good[head + 1..].iter().position(|&b| b == b'\n').unwrap() + 1;
    for i in 0..text {
        for b in [0, b'9', b'-', b'\n', 0xff] {
            let mut bad = good.clone();
            bad[i] = b;
            fs::write(&path, bad).unwrap();
            if let Ok(h) = file::head(&path, "surf_test") {
                let p = h.player;
                assert!(p.pos.iter().chain(&p.vel).all(|x| x.abs() <= 1e6));
                assert!(p.pitch.abs() <= 89.);
            }
            let _ = file::line(&path, "surf_test");
        }
    }
    let (words, rest) = good.split_at(text);
    let text = std::str::from_utf8(words).unwrap();
    let vel = text.lines().find(|l| l.starts_with("vel")).unwrap();
    for bad in [
        "vel nan 0 0",
        "vel inf 0 0",
        "vel 1 2",
        "vel 1 2 3 4",
        "vel 1e9 0 0",
    ] {
        let mut out = text.replacen(vel, bad, 1).into_bytes();
        out.extend_from_slice(rest);
        fs::write(&path, out).unwrap();
        assert!(file::head(&path, "surf_test").is_err(), "{bad}");
    }
}

#[test]
fn timer_line_round_trips_and_checks_its_numbers() {
    for ok in [
        "idle 0 0 0 0 0 0 held 0 - -",
        "armed 0 2 1 0 0 0 crossing 0.25 - 31.5",
        "finished 1 0 0 1 61.234 2 timing 0 40 39.5",
    ] {
        assert_eq!(Attempt::parse(ok).unwrap().text(), ok);
        assert!(
            Attempt::parse(ok).unwrap().kinds()[0] == Kind::Practice,
            "a file without a kind never counts"
        );
    }
    for bad in [
        "",
        "idle",
        "flying 0 0 0 0 0 0 held 0 - -",
        "idle -1 0 0 0 0 0 held 0 - -",
        "idle 0 0 2 0 0 0 held 0 - -",
        "running 0 0 0 0 nan 0 held 0 - -",
        "running 0 0 0 0 -1 0 held 0 - -",
        "running 0 0 0 0 1e300 0 held 0 - -",
        "idle 0 0 0 0 0 0 held 0 - - -",
    ] {
        assert!(Attempt::parse(bad).is_none(), "{bad}");
    }
    let c = fixture();
    let fits = |s: &str| c.fits(&Attempt::parse(s).unwrap());
    assert!(fits("running 0 2 0 0 1 0 held 0 - -"));
    assert!(!fits("running 0 3 0 0 1 0 held 0 - -"));
    assert!(!fits("handover 0 2 0 0 1 0 held 0 - -"));
    assert!(!fits("running 2 0 0 0 1 0 held 0 - -"));
    assert!(fits("running 1 0 0 0 1 2 held 0 - -"));
    assert!(!fits("running 1 0 0 0 1 3 held 0 - -"));
}

#[test]
fn line_cuts_at_teleports_stays_short_and_simplifies() {
    let mut l = Line::default();
    for i in 0..200 {
        l.fly([i as f32 * 20., 0., 0.], false);
    }
    l.fly([0., 9000., 0.], true);
    for i in 0..200 {
        l.fly([0., 9000. + i as f32 * 20., 0.], false);
    }
    let segments = |l: &Line| joined(&l.pairs(), 0.75, 16);
    let s = segments(&l);
    assert!(s.len() < 20, "{} segments for two straights", s.len());
    for [a, b] in &s {
        assert!((a[1] < 1.) == (b[1] < 1.), "drawn through the teleport");
    }
    // A bend keeps its shape.
    let mut bend = Line::default();
    for i in 0..400 {
        let a = i as f32 * 0.01;
        bend.fly([1000. * a.cos(), 1000. * a.sin(), 0.], false);
    }
    for [a, b] in segments(&bend) {
        let m = [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.];
        assert!(1000. - m[0].hypot(m[1]) < 1.5);
    }
    // Standing adds nothing; the cap drops the oldest and moves the breaks.
    let n = bend.points.len();
    let last = *bend.points.last().unwrap();
    for _ in 0..100 {
        bend.fly(last, false);
    }
    assert_eq!(bend.points.len(), n);
    let mut long = Line::default();
    for i in 0..POINTS * 2 + 200 {
        long.fly([i as f32 * 5., 0., 0.], i == POINTS * 2 - 1);
        long.shorten();
    }
    assert!(long.points.len() <= POINTS);
    let b = long.breaks[0] as usize;
    assert_eq!(long.points[b][0], (POINTS * 2 - 1) as f32 * 5.);
    // The part flown since a load, and taking ticks back.
    let part = l.since(l.points.len() - 10, l.ticks - 20);
    assert_eq!(
        (part.points.len(), part.ticks, part.breaks.len()),
        (10, 20, 0)
    );
    let ticks = long.ticks;
    long.rewind(long.points[long.points.len() - 11], 20);
    assert_eq!(long.ticks, ticks - 20);
    assert!(
        long.breaks
            .iter()
            .all(|&b| (b as usize) < long.points.len())
    );
}

#[test]
fn list_survives_a_restart_and_stops_at_its_limit() {
    let dir = Folder::new("list");
    let mut g = game(&dir);
    assert!(run(&mut g, "sl_load").unwrap_err().contains("no saves"));
    for i in 0..LIMIT {
        g.player.pos = [i as f32, 0., 0.];
        run(&mut g, "sl_save").unwrap();
    }
    assert!(run(&mut g, "sl_save").unwrap_err().contains("limit"));
    run(&mut g, "sl_del 3").unwrap();
    g.player = pose();
    g.saves.trail.fly([1., 2., 3.], false);
    run(&mut g, "sl_save").unwrap();
    g.player.pos = [-5., 0., 0.];
    run(&mut g, "savepos 1").unwrap();
    // Quit, start again.
    g.record.writer.finish();
    let foreign = dir.0.join("surf_test/readme.txt");
    fs::write(&foreign, "mine").unwrap();
    fs::write(dir.0.join("surf_test/0002.save"), "broken").unwrap();
    let mut g = Game::spawn(Spawn::local(Player::default()));
    g.course = Some(fixture());
    let notes = g.saves.open("surf_test", Some(&dir.0));
    assert!(notes.len() == 1 && notes[0].contains("0002"), "{notes:?}");
    assert_eq!(g.saves.list.len(), LIMIT - 1);
    assert_eq!(g.saves.cursor, LIMIT - 2);
    assert_eq!(g.saves.list[0].head.player.pos, [-5., 0., 0.]);
    run(&mut g, "sl_load").unwrap();
    assert_eq!((g.player.pos, g.player.vel), (pose().pos, pose().vel));
    assert_eq!((g.player.pitch, g.player.yaw), (pose().pitch, pose().yaw));
    assert_eq!((g.player.eye, g.player.ducked), (45.5, 1));
    assert_eq!(g.saves.trail.points, [[1., 2., 3.], pose().pos]);
    // Next from the last goes to the first, previous back again.
    run(&mut g, "sl_next").unwrap();
    assert_eq!((g.saves.cursor, g.player.pos[0]), (0, -5.));
    run(&mut g, "sl_prev").unwrap();
    assert_eq!(g.saves.cursor, LIMIT - 2);
    // One press only asks, any other save key takes the question back.
    run(&mut g, "sl_delall").unwrap();
    run(&mut g, "sl_first").unwrap();
    run(&mut g, "sl_delall").unwrap();
    assert_eq!(g.saves.list.len(), LIMIT - 1);
    run(&mut g, "sl_delall").unwrap();
    assert!(g.saves.list.is_empty());
    g.record.writer.finish();
    // Never anything it did not write or could not read.
    let mut left = fs::read_dir(dir.0.join("surf_test"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    left.sort();
    #[cfg(windows)]
    assert_eq!(left, [".wos-lock", "0002.save", "readme.txt"]);
    #[cfg(unix)]
    assert_eq!(left, ["0002.save", "readme.txt"]);
}

#[test]
fn a_load_makes_a_segmented_run_until_a_real_start() {
    let dir = Folder::new("practice");
    let mut g = game(&dir);
    let at = |x: f32, ground: i32, speed: f32| Player {
        pos: [x, 0., 0.],
        vel: [speed, 0., 0.],
        grounded: ground,
        ..Player::default()
    };
    let step = |g: &mut Game, a: Player, b: Player| {
        g.course.as_mut().unwrap().tick(&a, &b, 0.015);
    };
    let kind = |g: &Game| g.course.as_ref().unwrap().attempt().kinds()[0];
    step(&mut g, at(-100., 0, 900.), at(0., 0, 900.));
    step(&mut g, at(0., 0, 900.), at(100., 0, 900.));
    g.player = at(100., 0, 900.);
    run(&mut g, "sl_save").unwrap();
    assert_eq!(kind(&g), Kind::Clean, "saving alone keeps the run");
    run(&mut g, "sl_load").unwrap();
    assert_eq!(kind(&g), Kind::Segmented);
    assert_eq!(g.course.as_ref().unwrap().display(0.).status, "SEGMENTED");
    // Flying through a start zone with the saved speed is not a start.
    step(&mut g, at(100., 0, 900.), at(0., 0, 900.));
    step(&mut g, at(0., 0, 900.), at(0., 1, 900.));
    step(&mut g, at(0., 0, 200.), at(0., 0, 200.));
    assert_eq!(kind(&g), Kind::Segmented);
    // Standing there at walking speed is.
    g.course.as_mut().unwrap().reset();
    g.course.as_mut().unwrap().at_best(Kind::Practice);
    step(&mut g, at(-100., 1, 200.), at(0., 1, 200.));
    assert_eq!(kind(&g), Kind::Clean);
}

#[test]
fn a_try_ends_where_the_map_sends_it_back() {
    let dir = Folder::new("fail");
    let mut g = game(&dir);
    let fly = |g: &mut Game, x: f32, warp: bool| {
        let a = g.player;
        g.player.pos[0] = x;
        g.player.vel = [900., 0., 0.];
        g.player.teleports += i32::from(warp);
        g.warped = warp;
        g.course.as_mut().unwrap().tick(&a, &g.player, 0.015);
        g.trail();
    };
    fly(&mut g, 0., false);
    for x in 1..9 {
        fly(&mut g, x as f32 * 20., false);
    }
    run(&mut g, "sl_save").unwrap();
    assert!(!g.saves.practising());
    run(&mut g, "sl_load").unwrap();
    for x in 9..40 {
        fly(&mut g, 160. + (x - 8) as f32, false);
    }
    assert!(g.saves.practising() && g.saves.list[0].last_try.points.is_empty());
    fly(&mut g, 0., true);
    let tried = &g.saves.list[0].last_try;
    assert_eq!((tried.ticks, tried.breaks.len()), (31, 0));
    assert!(
        tried.points.iter().all(|p| p[0] > 100.),
        "drew the way back"
    );
    // Both lines stay up while waiting, and go once a new run is on its way.
    fly(&mut g, 1., false);
    assert!(g.saves.practising());
    g.course.as_mut().unwrap().reset();
    fly(&mut g, 0., false);
    fly(&mut g, 100., false);
    assert!(!g.saves.practising());
    assert_eq!(g.saves.trail.points, [[0., 0., 0.], [100., 0., 0.]]);
}

#[cfg(surf_trial)]
#[test]
fn trial_parked_taps_do_not_leak_into_resume() {
    use crate::input::Input;
    for release in [12_u64, 21] {
        let (mut c, mut g) = (
            Console::new("test", false),
            Game::new("", Some(([0.; 3], [0.; 3]))).unwrap(),
        );
        c.run("bind h +sl_hold");
        c.event(&Event::sample(1, 2, "H"));
        c.actions.clear(); // emulate completed load at the start of the interval
        g.saves.parked = true;
        let mut q = Input::new(0);
        let mut events = [
            Event::sample(2_000_000, 2, "Space"),
            Event::sample(3_000_000, 3, "Space"),
            Event::sample(4_000_000, 12, ""),
            Event::sample(5_000_000, 13, ""),
            Event::sample(release * 1_000_000, 3, "H"),
        ]
        .into_iter();
        q.poll(|| events.next());
        let f = q.frame(30_000_000, &mut c, &mut g, false, |g, c| {
            g.tick(c);
            assert_eq!(g.cmd.jump, 0);
            true
        });
        assert_eq!(f.states, if release < 15 { 2 } else { 1 });
    }
}

#[test]
fn window_keys_belong_to_it_only_while_it_is_open() {
    let mut c = Console::new("surf_test", false);
    c.run("bind 3 \"echo mine\"");
    let press = |c: &mut Console, kind, key: &str| {
        let mut e = Event::sample(0, kind, key);
        e.key = i32::from(key.as_bytes()[0]);
        c.event(&e);
    };
    let take = |c: &mut Console| {
        let all = c.actions.drain(..);
        all.map(|a| a.trim().to_owned()).collect::<Vec<_>>()
    };
    press(&mut c, 2, "1");
    press(&mut c, 2, "2");
    assert_eq!(take(&mut c), ["sl_save", "sl_load"]);
    assert!(c.down("+sl_hold"));
    press(&mut c, 3, "2");
    press(&mut c, 3, "1");
    assert!(!c.down("+sl_hold"));
    press(&mut c, 2, "3");
    press(&mut c, 3, "3");
    assert!(take(&mut c).is_empty(), "3 is a bind of the player's own");
    press(&mut c, 2, "Z");
    assert!(c.saves);
    press(&mut c, 2, "3");
    assert!(
        c.down("+sl_hold"),
        "every key that goes somewhere holds there"
    );
    press(&mut c, 3, "3");
    assert!(!c.down("+sl_hold"));
    press(&mut c, 2, "4");
    press(&mut c, 3, "4");
    press(&mut c, 2, "7");
    assert_eq!(take(&mut c), ["sl_next", "sl_prev", "sl_del"]);
    let mut repeat = Event::sample(0, 2, "7");
    repeat.clicks = 1;
    c.event(&repeat);
    assert!(take(&mut c).is_empty(), "a held key removed another save");
    press(&mut c, 2, "W");
    assert!(c.down("+forward"), "movement goes on under the window");
    press(&mut c, 2, "0");
    assert!(!c.saves);
}

// Real movement. A course map and the same map in free play.
fn start(native: bool, dir: &Folder) -> Game {
    use crate::{maps, play::surf::Surf};
    let mut g = if native {
        Game::new(MAP, None).unwrap()
    } else {
        let world = Surf::read(&maps::open("surf_anubis").unwrap()).unwrap();
        let mut g = Game::spawn(Spawn::local(world.spawn));
        g.begin_surf(Box::new(world));
        g
    };
    g.saves.open("surf_anubis", Some(&dir.0));
    g
}
fn state(g: &Game) -> [u32; 9] {
    let p = &g.player;
    let [x, y, z] = p.pos;
    let [a, b, c] = p.vel;
    [x, y, z, a, b, c, p.yaw, p.eye, p.ducked as f32].map(f32::to_bits)
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_saves_are_exact_now_and_after_a_restart() {
    let _guard = MOVER.lock().unwrap();
    for native in [true, false] {
        let dir = Folder::new(if native { "course" } else { "free" });
        let mut g = start(native, &dir);
        let mut c = Console::new("surf_anubis", false);
        let act = |g: &mut Game, c: &mut Console, cmd: &str| {
            c.run(cmd);
            g.actions(c);
        };
        act(&mut g, &mut c, "+forward;+left;+duck");
        for _ in 0..200 {
            g.tick(&mut c);
        }
        assert_eq!(g.player.ducked, 1, "native {native}");
        assert!(g.saves.trail.points.len() > 20);
        act(&mut g, &mut c, "sl_save");
        let saved = state(&g);
        let line = g.saves.trail.points.len();
        let mut future = vec![];
        for _ in 0..150 {
            g.tick(&mut c);
            future.push(state(&g));
        }
        // Same session: the same tick, and the same ticks after it.
        for _ in 0..2 {
            act(&mut g, &mut c, "sl_load");
            assert_eq!(state(&g), saved, "native {native}");
            for (i, want) in future.iter().enumerate() {
                g.tick(&mut c);
                assert_eq!(state(&g), *want, "native {native}, tick {i}");
            }
        }
        act(&mut g, &mut c, "sl_load");
        assert_eq!(g.saves.list[0].last_try.ticks, 150);
        assert!(g.saves.trail.points.len().abs_diff(line) <= 1);
        // Held: nothing moves, not even the view.
        c.run("+sl_hold");
        g.actions(&mut c);
        for _ in 0..40 {
            c.dx = 30.;
            g.look(&mut c);
            g.tick(&mut c);
        }
        assert_eq!(state(&g), saved);
        c.run("-sl_hold");
        g.tick(&mut c);
        assert_eq!(state(&g), future[0]);
        // Quit and start: the pose, speed, view and posture.
        drop(g);
        let mut g = start(native, &dir);
        for _ in 0..60 {
            g.tick(&mut c);
        }
        assert_ne!(state(&g), saved);
        act(&mut g, &mut c, "sl_load");
        assert_eq!(state(&g), saved, "native {native}");
        assert!(g.saves.trail.points.len().abs_diff(line) <= 1);
        if native {
            // The recording leads back to all that the mover knew.
            for (i, want) in future.iter().enumerate() {
                g.tick(&mut c);
                assert_eq!(state(&g), *want, "tick {i} after a restart");
            }
            continue;
        }
        // Free play has no recording. It flies on nearly as before: only hidden
        // mover state is new.
        for _ in 0..20 {
            g.tick(&mut c);
        }
        let far = (0..3)
            .map(|i| (g.player.pos[i] - f32::from_bits(future[19][i])).abs())
            .fold(0., f32::max);
        assert!(far < 4., "native {native}: {far} units off after 20 ticks");
        assert_eq!(g.player.ducked, 1);
    }
}

/// Keys and mouse of one tick, the same however often it is flown.
type Moved = (Option<(&'static str, bool)>, [f32; 2]);
struct Hand(Vec<Moved>);
impl Hand {
    const KEYS: [&'static str; 6] = ["forward", "moveleft", "moveright", "jump", "duck", "left"];
    fn new(seed: u64, ticks: usize) -> Self {
        let mut x = seed | 1;
        let mut random = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let mut down = [false; 6];
        let mut turn = 0.;
        let tick = |i| {
            let key = (i == 0 || random(9) == 0).then(|| {
                // Off at once, and rarely stopping.
                let k = if i == 0 {
                    0
                } else {
                    random(24).min(5) as usize
                };
                down[k] = !down[k];
                turn = random(41) as f32 - 20.;
                (Self::KEYS[k], down[k])
            });
            (key, [turn, random(3) as f32 - 1.])
        };
        Self((0..ticks).map(tick).collect())
    }
    /// As if the hand had been there from the start. Of two opposite keys the
    /// later one counts.
    fn take_over(&self, c: &mut Console, at: usize) {
        Self::KEYS.iter().for_each(|key| c.run(&format!("-{key}")));
        let keys = self.0[..at].iter().enumerate();
        let keys = keys.filter_map(|(i, t)| Some((i, t.0?)));
        for (i, (key, down)) in keys.clone() {
            if down && !keys.clone().any(|(k, other)| k > i && other.0 == key) {
                c.run(&format!("+{key}"));
            }
        }
    }
    fn tick(&self, g: &mut Game, c: &mut Console, at: usize) {
        let (key, [dx, dy]) = self.0[at];
        if let Some((key, down)) = key {
            c.run(&format!("{}{key}", if down { '+' } else { '-' }));
        }
        (c.dx, c.dy) = (dx, dy);
        g.look(c);
        g.tick(c);
    }
}
/// All that shows whether two flights are the same one.
fn moment(g: &Game) -> ([u32; 9], i32, String) {
    let timer = g.course.as_ref().unwrap().attempt().text();
    (state(g), g.player.grounded, timer)
}

/// Where a map pushes or slows whoever is there: a little above the middle of
/// each of its brushes.
pub(in crate::play) fn pushes(bsp: &[u8]) -> Vec<[f32; 3]> {
    let lump = |i: usize| {
        let word = |at| u32::from_le_bytes(bsp[at..at + 4].try_into().unwrap()) as usize;
        crate::pack::lump(bsp, word(8 + i * 16), word(12 + i * 16)).unwrap()
    };
    let (models, text) = (lump(14), lump(0));
    let models = models.as_chunks::<48>().0;
    let text = String::from_utf8_lossy(&text);
    let mut out = vec![];
    for e in text.split('}') {
        let value = |key: &str| {
            let at = e.find(&format!("\"{key}\""))? + key.len() + 2;
            e[at..].split('"').nth(1)
        };
        let class = value("classname").unwrap_or("");
        let gives = class == "trigger_multiple" && e.contains("basevelocity")
            || ["trigger_push", "trigger_setspeed"].contains(&class)
            || e.contains("ModifySpeed");
        let model = value("model").and_then(|m| m.strip_prefix('*')?.parse::<usize>().ok());
        let Some(m) = model.filter(|_| gives).and_then(|m| models.get(m)) else {
            continue;
        };
        let f = |i: usize| f32::from_le_bytes(m[i * 4..i * 4 + 4].try_into().unwrap());
        let origin = value("origin").unwrap_or("0 0 0").split(' ');
        let origin = origin.flat_map(str::parse::<f32>).collect::<Vec<_>>();
        out.push([
            (f(0) + f(3)) / 2. + origin[0],
            (f(1) + f(4)) / 2. + origin[1],
            f(2) + origin[2] + 30.,
        ]);
    }
    out
}

/// In flight, on ramps, crouching, before a teleport, and above all while the
/// map still owes the player a push: only the recording knows of that.
#[test]
#[ignore = "requires the local reviewed maps and exclusive mover access"]
fn practice_a_save_is_exact_after_a_restart() {
    use crate::{course::Course, maps, play::record::carried};
    const TICKS: usize = 600;
    const AFTER: usize = 200;
    enum From {
        Start(usize, usize),
        Drop([f32; 3]),
    }
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("cold");
    let (mut saves, mut owed, mut ramps, mut wrong) = (0, 0, 0, vec![]);
    let mut longest = 0;
    for level in ["anubis", "boreas", "demise", "tensor2", "garden", "null"] {
        let level = &format!("surf_{level}");
        let files = maps::open(level).unwrap();
        let path = maps::find(level).unwrap().1;
        let begin = || {
            let mut g = Game::new(path.to_str().unwrap(), None).unwrap();
            g.points = maps::viewpoints(&files).unwrap();
            g.course = Some(Course::load(&crate::paths::maps(), level).unwrap());
            g.saves.open_in(level, &dir.0);
            g
        };
        let mut g = begin();
        let starts = (1..30).map(|s| (0, s)).chain((1..12).map(|b| (b, 1)));
        let mut from = starts.map(|(t, s)| From::Start(t, s)).collect::<Vec<_>>();
        let push = pushes(&fs::read(&path).unwrap());
        from.extend(
            push.iter()
                .cycle()
                .take(push.len() * 6)
                .copied()
                .map(From::Drop),
        );
        // Ahead of the starts and above: mostly down onto a ramp.
        for (i, (_, p, angles)) in g.points.iter().enumerate().take(30) {
            let far = 300. + (i * 977 % 2000) as f32;
            let (y, x) = angles[1].to_radians().sin_cos();
            from.push(From::Drop([p[0] + x * far, p[1] + y * far, p[2] + 150.]));
        }
        for (n, from) in from.into_iter().enumerate() {
            let mut c = Console::new(level, false);
            c.run("run_prestrafe 0");
            let place = |g: &mut Game, c: &mut Console| match from {
                From::Start(track, stage) => g.place(track, stage, true).is_ok(),
                From::Drop([x, y, z]) => {
                    g.place(0, 1, false).unwrap();
                    c.run(&format!("setpos {x} {y} {z}"));
                    g.actions(c);
                    true
                }
            };
            if !place(&mut g, &mut c) {
                continue;
            }
            let hand = Hand::new(0x2545_f491_4f6c * (n as u64 + 3), TICKS + AFTER);
            let mut seen = vec![];
            let mut made = vec![];
            let (mut was, mut since) = ([false; 2], 0);
            for t in 0..TICKS + AFTER {
                hand.tick(&mut g, &mut c, t);
                seen.push(moment(&g));
                let is = [!carried().1, g.player.boarding != 0];
                since = if is == [false; 2] { 0 } else { since + 1 };
                longest = longest.max(since);
                let new = is[0] && !was[0] || is[1] && !was[1];
                was = is;
                let due = t < TICKS && (new || t % 131 == 130) && made.len() < 8;
                let kept = |g: &Game| g.record.kept_now(&g.player);
                if due && kept(&g).is_some_and(|r| r.data.len() > 0) {
                    run(&mut g, "sl_save").unwrap();
                    owed += u32::from(is[0]);
                    ramps += u32::from(is[1]);
                    made.push(t);
                }
            }
            g.record.writer.finish();
            // One real new start a map, with the world built anew.
            if n == 0 {
                drop(g);
                g = begin();
                assert!(place(&mut g, &mut c));
            }
            g.saves.forget_memory();
            for (i, &t) in made.iter().enumerate() {
                let said = run(&mut g, &format!("sl_load {}", i + 1)).unwrap();
                hand.take_over(&mut c, t + 1);
                let mut off = None;
                for k in 0..=AFTER {
                    if k > 0 {
                        hand.tick(&mut g, &mut c, t + k);
                    }
                    if moment(&g) != seen[t + k] {
                        off = Some((k, moment(&g), seen[t + k].clone()));
                        break;
                    }
                }
                if let Some((k, is, was)) = off {
                    let f = |m: ([u32; 9], i32, String)| (m.0.map(f32::from_bits), m.1, m.2);
                    let (is, was) = (f(is), f(was));
                    wrong.push(format!(
                        "{level} {n}, saved at {t}, after {k} ticks ({said})\n  {is:?}\n  {was:?}"
                    ));
                }
                saves += 1;
            }
            run(&mut g, "sl_delall").unwrap();
            run(&mut g, "sl_delall").unwrap();
        }
    }
    eprintln!("{saves} saves: {owed} with a push to come, {ramps} on a ramp");
    eprintln!("up to {longest} ticks in a row on a ramp or with a push to come");
    for w in wrong.iter().take(8) {
        eprintln!("{w}");
    }
    assert!(wrong.is_empty(), "{} of {saves}", wrong.len());
    assert!(saves > 500 && owed > 40 && ramps > 50);
}

/// The recording of a save is gone, does not lead to it, or was made with
/// another movement: it is said, and it never passes for exact.
#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_a_save_says_when_it_is_not_exact() {
    use crate::play::record::{file::MOTION, tests as recorder};
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("inexact");
    let mut g = recorder::game();
    let from = g.player.pos;
    g.course = Some(crate::course::display_tests::walk(
        from,
        from[0] + 50_000.,
        "hall",
    ));
    g.saves.open_in("surf_anubis", &dir.0);
    g.record.open("surf_anubis", false);
    g.restart();
    let mut c = Console::new("surf_anubis", false);
    let mut hand = recorder::Hand::new(0);
    hand.play(&mut g, &mut c, 3.);
    run(&mut g, "sl_save").unwrap();
    g.record.writer.finish();
    let there = moment(&g);
    let at = dir.0.join("surf_anubis");
    let files = [super::tape_path(&at, 1, false), super::path(&at, 1)].map(|p| {
        let bytes = fs::read(&p).unwrap();
        (p, bytes)
    });
    let [(tape, good), (save, head)] = &files;
    let swap = |bytes: &[u8], from: &str, to: &str| {
        let at = bytes.windows(from.len()).position(|w| w == from.as_bytes());
        let at = at.unwrap_or_else(|| panic!("no {from}"));
        [&bytes[..at], to.as_bytes(), &bytes[at + from.len()..]].concat()
    };
    let text = String::from_utf8_lossy(head).into_owned();
    let vel = text.lines().find(|l| l.starts_with("vel ")).unwrap();
    let moved = swap(head, vel, "vel 100 0 0");
    let older = swap(good, MOTION, &"0".repeat(MOTION.len()));
    for (run_file, save_file, said, kind) in [
        (Some(good), head, "u/s", Kind::Segmented),
        // Another version's, but it still flies the same.
        (Some(&older), head, "u/s", Kind::Segmented),
        (
            Some(&older),
            &moved,
            "changed since: practice)",
            Kind::Practice,
        ),
        (Some(good), &moved, "(not exact)", Kind::Segmented),
        (None, head, "missing: not exact)", Kind::Segmented),
    ] {
        let _ = fs::remove_file(tape);
        if let Some(bytes) = run_file {
            fs::write(tape, bytes).unwrap();
        }
        fs::write(save, save_file).unwrap();
        g.saves.open_in("surf_anubis", &dir.0);
        g.restart();
        for _ in 0..2 {
            let note = run(&mut g, "sl_load").unwrap();
            assert!(note.ends_with(said), "{note}, not {said}");
            // All that can be seen of it is right even without a recording.
            assert_eq!(moment(&g) == there, save_file == head, "{note}");
            let kinds = g.course.as_ref().unwrap().attempt().kinds();
            assert_eq!(kinds[0], kind, "{note}");
            hand.play(&mut g, &mut c, 0.5);
        }
    }
}
