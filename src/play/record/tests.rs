// SPDX-License-Identifier: GPL-2.0-or-later
use super::file::{Item, Run, name};
use crate::{
    console::Console,
    course::{Attempt, Course, display_tests::walk},
    input::Input,
    play::{Game, MAP, MOVER, saves::file::Head},
    video::Event,
};
use std::fs;

const ALL: [Item; 17] = [
    Item::Tick,
    Item::Moves([450., -450., 0.], 5),
    Item::Rules([0.015, 800., 150., 5., 4., 75., 260., 3500., 4.]),
    Item::View([-12.25, 87.123_46]),
    Item::Look([0.5, 0.022, 0.022]),
    Item::From(3),
    Item::Mouse(125, [3., -4.]),
    Item::Mouse(-7, [-65535., 65535.]),
    Item::Mouse(1_000_000, [0.503_906_25, -1.25]),
    Item::Mouse(0, [-0., 1.]),
    Item::Key(8, 0, 26, true),
    Item::Key(8, 1, 1, false),
    Item::Wheel(300_000, -1.),
    Item::Axis(16_000, 3, -32768.),
    Item::Key(9, 2, 1, true),
    Item::FocusLost(1),
    Item::Mark(960_000, [-3216.5, 0.1, 1e-7]),
];

fn sample() -> Run {
    let mut run = Run {
        map: "surf_test".into(),
        motion: super::file::MOTION.into(),
        start: Head {
            created: 1_798_600_000,
            map_bytes: 77,
            attempt: Attempt::parse("armed 0 0 0 0 0 0 held 0 - -"),
            ..Head::default()
        },
        carried: [1., 0., 0., 0., 2., 0., 0., 0., 0., 0., 32767., 0., 0., 0.],
        end: Attempt::parse("finished 0 2 0 1 48.93 0 timing 40.5 12.25 -"),
        ticks: 3262,
        devices: vec!["mouse 7 A\nB".into(), "keyboard 3 unknown".into()],
        keys: vec![(0, 26, "+forward".into()), (1, 1, "+left".into())],
        ..Run::default()
    };
    ALL.iter().for_each(|i| i.put(&mut run.data));
    run
}

#[test]
fn recording_keeps_everything_and_refuses_damage() {
    let run = sample();
    let mut file = run.text(&["mouse 33e4:3617 C".into()]).into_bytes();
    let text = file.len();
    file.extend(&run.data);
    let back = Run::parse(&file).unwrap();
    assert_eq!(back.items().unwrap(), ALL);
    // NaN-free comparison above treats -0 as 0: check its bits as well.
    let Item::Mouse(_, [x, _]) = back.items().unwrap()[9] else {
        panic!()
    };
    assert!(x.is_sign_negative());
    assert_eq!((back.carried, back.ticks), (run.carried, run.ticks));
    assert_eq!(back.end.unwrap().text(), run.end.unwrap().text());
    assert_eq!(back.devices, ["mouse 7 A B", "keyboard 3 unknown"]);
    assert_eq!(back.keys, run.keys);
    assert_eq!(name(&run, 5), "5-main-48.930.run");
    for n in (0..file.len()).step_by(3) {
        assert!(Run::parse(&file[..n]).is_err(), "{n} bytes");
    }
    for i in 0..file.len() {
        for b in [0, b'9', b'\n', 0xff] {
            let mut bad = file.clone();
            bad[i] = b;
            if let Ok(run) = Run::parse(&bad) {
                let _ = run.items(); // an answer or an error, never a panic
            }
        }
    }
    assert!(text < 1200);
}

#[test]
fn an_ordinary_mouse_costs_a_few_bytes_a_count() {
    let mut data = vec![];
    for i in 0..1000 {
        Item::Mouse(1000, [(i % 9) as f32 - 4., 2.]).put(&mut data);
    }
    assert_eq!(data.len(), 5000);
}

#[test]
fn nothing_from_a_menu_the_console_or_an_unbound_key_is_recorded() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    let mut c = Console::new("surf_test", false);
    c.run("bind h \"echo my secret\"");
    g.record.tape = Some(super::Tape {
        run: Run::default(),
        view: g.player,
        look: None,
        moves: None,
        rules: None,
        from: None,
        last: 0,
    });
    let mut q = Input::new(0);
    let mut at = 0;
    let mut send = |g: &mut Game, c: &mut Console, kind: i32, key: &str, code: i32| {
        at += 1000;
        let mut e = Event::sample(at, kind, key);
        (e.key, e.dx) = (code, 3.);
        let mut e = Some(e);
        q.poll(|| e.take());
        q.frame(at, c, g, false, |_, _| true);
        g.record.tape.as_ref().unwrap().run.data.len()
    };
    let none = send(&mut g, &mut c, 2, "P", 19); // not bound to anything
    assert_eq!(none, 0);
    let walk = send(&mut g, &mut c, 2, "W", 26);
    assert!(walk > 0);
    let custom = send(&mut g, &mut c, 2, "H", 11);
    assert!(custom > walk);
    let run = &g.record.tape.as_ref().unwrap().run;
    assert_eq!(
        run.keys,
        [(0, 26, "+forward".into()), (0, 11, "other".into())]
    );
    let open = send(&mut g, &mut c, 2, "`", 53); // the key itself is a bind
    for (kind, key) in [(2, "W"), (3, "W"), (4, "secret"), (5, ""), (6, ""), (8, "")] {
        assert_eq!(send(&mut g, &mut c, kind, key, 26), open, "{kind}");
    }
    let _ = send(&mut g, &mut c, 2, "`", 53);
    assert!(send(&mut g, &mut c, 5, "", 0) > open);
}

/// A thousand mouse counts a second, keys at odd moments, uneven frames.
fn play(g: &mut Game, c: &mut Console, seconds: f64) {
    let mut q = Input::new(0);
    let (mut at, mut n) = (0, 0u64);
    let end = (seconds * 1e9) as u64;
    let mut keys = vec![
        (5_000_000, 2, "W", 26),
        (610_000_000, 2, "D", 7),
        (900_300_000, 2, "Space", 44),
        (961_700_000, 3, "Space", 44),
        (1_000_000_000, 2, "Q", 20),
        (1_090_000_000, 3, "Q", 20),
        (1_100_000_000, 2, "E", 8),
        (1_190_000_000, 3, "E", 8),
        (1_200_000_000, 3, "D", 7),
        (1_300_100_000, 2, "A", 4),
        (1_500_000_000, 3, "A", 4),
    ]
    .into_iter()
    .peekable();
    while at < end && !g.quit {
        let frame = at + 1_000_000 + n % 7 * 900_000;
        let mut events = vec![];
        while at < frame {
            at += 1_000_123;
            n += 1;
            while let Some((t, kind, key, code)) = keys.next_if(|k| k.0 <= at) {
                let mut e = Event::sample(t, kind, key);
                (e.key, e.device) = (code, 3);
                events.push(e);
            }
            let mut e = Event::sample(at, 5, "");
            e.device = 7 + u32::from(n > 1500);
            let wave = (n as f32 * 0.013).sin();
            (e.dx, e.dy) = (
                (wave * 6.).round(),
                if n % 3 == 0 { 0.251 * wave } else { 0. },
            );
            events.push(e);
        }
        let mut events = events.into_iter();
        q.poll(|| events.next());
        q.frame(at, c, g, false, |g, c| {
            g.tick(c);
            true
        });
    }
}

fn course(g: &Game) -> Course {
    let from = g.player.pos;
    walk(from, from[0] + 420., "hall")
}
fn game() -> Game {
    let mut g = Game::new(MAP, None).unwrap();
    let mut c = Console::new("surf_anubis", false);
    // The spawn drops into a long hall. Lay the course along its floor.
    for _ in 0..200 {
        g.tick(&mut c);
    }
    assert_eq!(g.player.grounded, 1);
    g.points = vec![("hall".into(), g.player.pos, [0.; 3])];
    g.course = Some(course(&g));
    g
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_recorded_runs_play_again_exactly() {
    let _guard = MOVER.lock().unwrap();
    let dir = std::env::temp_dir().join(format!("wosnext-runs-{}", std::process::id()));
    let mut g = game();
    let mut c = Console::new("surf_anubis", false);
    g.record.map = "surf_anubis".into();
    g.record.dir = Some(dir.clone());
    g.restart();
    // Longer than the lead: the wait must not pile up.
    let mut q = Input::new(0);
    q.frame(100, &mut c, &mut g, false, |_, _| true);
    for _ in 0..1500 {
        g.tick(&mut c);
    }
    play(&mut g, &mut c, 3.5);
    let label = g.course_label.clone();
    assert!(label.contains("finished"), "{label} at {:?}", g.player.pos);
    assert!(g.record.tape.is_none(), "the course is over");
    drop(g); // waits for the file
    let files = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(files.len(), 1, "{files:?}");
    let path = &files[0];
    let run = Run::read(path).unwrap();
    assert!(run.ticks < 667 + 400, "{} ticks", run.ticks);
    assert_eq!(run.devices.len(), 3, "{:?}", run.devices);
    assert!(run.keys.iter().any(|k| k.2 == "+jump"));
    let items = run.items().unwrap();
    let views = items.iter().filter(|i| matches!(i, Item::View(_))).count();
    assert!(
        (10..=14).contains(&views),
        "{views} views: only the turn keys"
    );
    let mut g = game();
    let said = g.check_run(path).unwrap();
    assert!(said.starts_with("Same run: 0:0"), "{said}");
    eprintln!("{said}; {} bytes", fs::metadata(path).unwrap().len());
    // One mouse count more, or another sensitivity: not the same run.
    for change in [0, 1] {
        let mut bad = run.clone();
        bad.data.clear();
        for (i, item) in items.iter().enumerate() {
            let item = match *item {
                Item::Mouse(us, [x, y]) if change == 0 && i == items.len() / 2 => {
                    Item::Mouse(us, [x + 9., y])
                }
                Item::Look([_, a, b]) if change == 1 => Item::Look([0.51, a, b]),
                item => item,
            };
            item.put(&mut bad.data);
        }
        let error = g.replay_run(&bad).unwrap_err().to_string();
        assert!(error.contains("not the same run at tick"), "{error}");
    }
    // A run from a save is practice and leaves nothing behind.
    g.record.dir = Some(dir.clone());
    g.saves.live();
    g.restart();
    play(&mut g, &mut c, 0.8);
    c.run("sl_save;sl_load");
    g.actions(&mut c);
    play(&mut g, &mut c, 3.5);
    assert!(
        g.course_label.contains("finished from a save"),
        "{}",
        g.course_label
    );
    drop(g);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_dir_all(&dir).unwrap();
}

/// Every start of every course: boosters, stages, teleports back, water.
#[test]
#[ignore = "requires the local reviewed maps and exclusive mover access"]
fn practice_recorded_tries_match_on_every_course() {
    use crate::maps;
    const KEYS: [(&str, i32); 7] = [
        ("W", 26),
        ("W", 26),
        ("A", 4),
        ("D", 7),
        ("Space", 44),
        ("Left Ctrl", 224),
        ("Q", 20),
    ];
    let _guard = MOVER.lock().unwrap();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut random = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let (mut tries, mut back) = (0, 0);
    for level in ["anubis", "boreas", "demise", "tensor2", "garden", "null"] {
        let level = &format!("surf_{level}");
        let files = maps::open(level).unwrap();
        let path = maps::find(level).unwrap().1;
        let mut g = Game::new(path.to_str().unwrap(), None).unwrap();
        g.points = maps::viewpoints(&files).unwrap();
        g.course = Some(Course::load(level).unwrap());
        let starts = (1..30).map(|s| (0, s)).chain((1..12).map(|b| (b, 1)));
        for (track, stage) in starts {
            if g.place(track, stage, true).is_err() {
                continue;
            }
            let mut c = Console::new(level, false);
            let mut q = Input::new(0);
            let (mut at, mut turn) = (0, 0.);
            let mut held = vec![];
            for _ in 0..1200 {
                let mut events = vec![];
                for _ in 0..12 {
                    at += 1_000_000;
                    let mut e = Event::sample(at, 5, "");
                    (e.dx, e.dy) = (turn, random(3) as f32 - 1.);
                    events.push(e);
                }
                if random(12) == 0 {
                    turn = random(41) as f32 * 0.5 - 10.;
                    let (key, code) = KEYS[random(7) as usize];
                    let down = !held.contains(&key);
                    if down {
                        held.push(key);
                    } else {
                        held.retain(|k| *k != key);
                    }
                    let mut e = Event::sample(at, if down { 2 } else { 3 }, key);
                    e.key = code;
                    events.push(e);
                }
                let mut events = events.into_iter();
                q.poll(|| events.next());
                q.frame(at, &mut c, &mut g, false, |g, c| {
                    g.tick(c);
                    true
                });
            }
            let run = g.record.cut(None, &g.player).expect("no recording");
            back += g.player.teleports.min(1);
            let place = format!("{level} {track}/{stage}: {}", g.course_label);
            let said = g.replay_run(&run);
            assert!(said.is_ok(), "{place}, {} ticks: {said:?}", run.ticks);
            tries += 1;
        }
    }
    eprintln!("{tries} tries equal, {back} with teleports");
    assert!(tries > 30 && back > 10);
}
