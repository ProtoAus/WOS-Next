// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{
    console::Console,
    course::{Kind, display_tests::walk},
    input::Input,
    play::{
        Game, MOVER, Player,
        record::{
            file::{Item, Run},
            tests::{Folder, Hand, game},
        },
    },
    video::Event,
};
use std::time::Duration;

fn act(g: &mut Game, c: &mut Console, line: &str) {
    c.actions.push_back(line.into());
    g.actions(c);
}
/// Frames until the wanted moment is on screen.
fn shown(g: &mut Game, c: &mut Console) {
    for _ in 0..2000 {
        let _ = g.watch_frame(c, Duration::from_millis(4));
        let w = g.watch.as_ref().expect("the viewer closed");
        if w.posed == Some(w.at) && w.loading().is_none() {
            return;
        }
    }
    panic!("never ready");
}
fn state(p: &Player) -> [u32; 10] {
    let ([x, y, z], [u, v, w]) = (p.pos, p.vel);
    let grounded = p.grounded as f32;
    [x, y, z, u, v, w, p.pitch, p.yaw, p.eye, grounded].map(f32::to_bits)
}
fn clock(g: &Game) -> f64 {
    let a = g.course.as_ref().unwrap().attempt();
    a.clock().unwrap_or(-1.)
}
fn kind(g: &Game) -> Kind {
    g.course.as_ref().unwrap().attempt().kinds()[0]
}
fn key(g: &mut Game, c: &mut Console, kind: i32, name: &str, code: i32) {
    let mut e = Event::sample(0, kind, name);
    e.key = code;
    c.event(&e);
    g.actions(c);
}
fn note(g: &Game) -> String {
    let (text, bad) = g.saves.note().expect("nothing was said");
    assert!(!bad, "{text}");
    text.to_owned()
}
/// Not only against a wall: the same turns and jumps over and over.
fn fly(hand: &mut Hand, g: &mut Game, c: &mut Console, times: u32) {
    (0..times).for_each(|_| hand.play(g, c, 1.5));
}
/// In the hall with a finish far away, and everything a player has.
fn begin(dir: &Folder) -> (Game, Console) {
    let mut g = game();
    let from = g.player.pos;
    g.course = Some(walk(from, from[0] + 50_000., "hall"));
    g.saves.open_in("surf_anubis", &dir.0.join("saves"));
    g.enable_history().unwrap();
    g.record.open("surf_anubis", false);
    g.record.dir = Some(dir.0.join("runs"));
    g.record.map_bytes = g.saves.map_bytes;
    g.restart();
    (g, Console::new("surf_anubis", false))
}
/// The rewind key, twice where a clean run is under way.
fn rewind(g: &mut Game, c: &mut Console) {
    if kind(g) == Kind::Clean && clock(g) >= 5. {
        act(g, c, "rewind ");
        assert!(!g.watching() && note(g).contains("again"));
    }
    act(g, c, "rewind ");
    assert!(g.watching() && c.watch.open, "{:?}", c.lines.back());
    shown(g, c);
}
/// The recording so far is one that anybody can check.
fn sound(g: &mut Game, segments: usize) {
    let run = g.record.kept_now(&g.player).unwrap();
    let said = g.replay_run(run).unwrap();
    let want = format!("in {segments} segments");
    assert!(segments < 2 || said.contains(&want), "{said}");
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_back_in_the_own_run_and_on_from_there() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("again");
    let (mut g, mut c) = begin(&dir);
    act(&mut g, &mut c, "rewind ");
    assert!(!g.watching() && g.saves.note().unwrap().1, "nothing yet");
    let mut hand = Hand::new(0);
    fly(&mut hand, &mut g, &mut c, 6);
    let (end, ticks) = (state(&g.player), hand.seen.len());
    let ran = clock(&g);
    rewind(&mut g, &mut c);
    let w = g.watch.as_ref().unwrap();
    assert!(!w.playing && w.at == w.end && w.tries.len() == 1);
    assert_eq!(state(&g.player)[..6], end[..6]);
    let [now, all] = w.clock();
    assert!(
        (all - ran).abs() < 1e-6 && (now - ran).abs() < 1e-6,
        "{now} {all} {ran}"
    );
    // Back with the strafe key, slowly at first and always faster.
    let mut gone = vec![];
    key(&mut g, &mut c, 2, "A", 4);
    for _ in 0..60 {
        let at = g.watch.as_ref().unwrap().at;
        let _ = g.watch_frame(&mut c, Duration::from_millis(16));
        gone.push(at - g.watch.as_ref().unwrap().at);
    }
    key(&mut g, &mut c, 3, "A", 4);
    assert!(gone[0] < 2. && gone.is_sorted(), "{gone:?}");
    shown(&mut g, &mut c);
    let w = g.watch.as_ref().unwrap();
    assert!(w.at.fract() == 0. && w.at < w.end - 60. && w.camera.is_none());
    let tick = w.at as u32 - 1;
    // Only a save of it: the viewer stays, to the bit where it was.
    let picture = (state(&g.player), clock(&g), w.at);
    act(&mut g, &mut c, "viewer save");
    assert!(note(&g).starts_with("Saved #1"));
    shown(&mut g, &mut c);
    let w = g.watch.as_ref().unwrap();
    assert_eq!((state(&g.player), clock(&g), w.at), picture);
    // On from there, at once, with the key that is already held.
    key(&mut g, &mut c, 2, "W", 26);
    act(&mut g, &mut c, "viewer go");
    assert!(!g.watching() && !c.watch.open && !c.captured());
    assert!(note(&g).starts_with("Going on from #1"), "{}", note(&g));
    assert_eq!(g.saves.list.len(), 1, "the same moment is one save");
    assert!(c.down("+forward"));
    let run = g.record.kept_now(&g.player).unwrap();
    assert_eq!((run.ticks, run.cuts.len()), (tick, 1));
    let at = hand
        .seen
        .iter()
        .rposition(|p| state(p)[..6] == state(&g.player)[..6]);
    let at = at.expect("a moment that was flown");
    let here = (state(&g.player), clock(&g));
    assert!((ran - here.1 - (ticks - 1 - at) as f64 * 0.015).abs() < 1e-6);
    assert_eq!(kind(&g), Kind::Segmented);
    hand.play(&mut g, &mut c, 1.2);
    sound(&mut g, 2);
    // The last save leads there again; also after a new start of the game.
    for disk in [false, true] {
        if disk {
            g.saves.forget_memory();
            g.record.writer.finish();
        }
        act(&mut g, &mut c, "sl_load");
        assert_eq!((state(&g.player), clock(&g)), here, "disk {disk}");
        hand.play(&mut g, &mut c, 1.6);
        sound(&mut g, 2);
    }
    // Through the seam to before it: then that one never happened.
    rewind(&mut g, &mut c);
    let w = g.watch.as_mut().unwrap();
    assert_eq!(w.cuts.len(), 1);
    w.seek(f64::from(tick - 40));
    shown(&mut g, &mut c);
    act(&mut g, &mut c, "viewer go");
    assert_eq!(g.saves.list.len(), 2);
    assert_eq!(g.saves.cursor, 1, "the last save is the one to load");
    hand.play(&mut g, &mut c, 1.3);
    sound(&mut g, 2);
    // And to after it.
    rewind(&mut g, &mut c);
    let w = g.watch.as_mut().unwrap();
    w.seek(f64::from(tick + 20));
    shown(&mut g, &mut c);
    act(&mut g, &mut c, "viewer go");
    hand.play(&mut g, &mut c, 0.7);
    sound(&mut g, 3);
    // Changed their mind: as if nothing had been, but for the seam.
    let live = (
        state(&g.player),
        clock(&g),
        g.record.kept_now(&g.player).unwrap().ticks,
    );
    rewind(&mut g, &mut c);
    key(&mut g, &mut c, 2, "Escape", 41);
    assert!(!g.watching() && !c.watch.open);
    let now = g.record.kept_now(&g.player).unwrap();
    assert_eq!((state(&g.player), clock(&g), now.ticks), live);
    hand.play(&mut g, &mut c, 0.4);
    sound(&mut g, 4);
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_the_try_that_just_failed_can_go_on() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("failed");
    let (mut g, mut c) = begin(&dir);
    let mut hand = Hand::new(0);
    hand.play(&mut g, &mut c, 4.);
    let (failed, ran) = (hand.seen.len(), clock(&g));
    act(&mut g, &mut c, "restart ");
    // Standing at the start again, and a moment into the next try.
    c.run("-forward");
    let mut q = Input::new(hand.at);
    q.frame(hand.at, &mut c, &mut g, false, |_, _| true);
    for _ in 0..20 {
        g.tick(&mut c);
    }
    rewind(&mut g, &mut c);
    let w = g.watch.as_ref().unwrap();
    assert!(!w.tries[0].now && (w.time.seconds - ran).abs() < 1e-6);
    assert_eq!(state(&g.player)[..6], state(&hand.seen[failed - 1])[..6]);
    // The key again: the new try, and back.
    if w.tries.len() == 2 {
        act(&mut g, &mut c, "rewind ");
        shown(&mut g, &mut c);
        assert!(g.watch.as_ref().unwrap().tries[0].now);
        act(&mut g, &mut c, "rewind ");
        shown(&mut g, &mut c);
    }
    act(&mut g, &mut c, "viewer skip -1");
    shown(&mut g, &mut c);
    act(&mut g, &mut c, "viewer go");
    assert!((clock(&g) - (ran - 1.)).abs() < 0.02 && kind(&g) == Kind::Segmented);
    hand.play(&mut g, &mut c, 1.);
    sound(&mut g, 2);
    // A new start is a clean run as ever.
    act(&mut g, &mut c, "restart ");
    for _ in 0..20 {
        g.tick(&mut c);
    }
    hand.play(&mut g, &mut c, 1.);
    assert_eq!(kind(&g), Kind::Clean);
    sound(&mut g, 1);
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_without_a_time_can_be_rewound_too() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("untimed");
    let (mut g, mut c) = begin(&dir);
    let mut hand = Hand::new(0);
    // Out of the start first: in there everything begins anew.
    hand.play(&mut g, &mut c, 1.);
    act(&mut g, &mut c, "noclip ");
    act(&mut g, &mut c, "noclip ");
    hand.seen.clear();
    fly(&mut hand, &mut g, &mut c, 2);
    assert_eq!(kind(&g), Kind::Practice);
    for _ in 0..2 {
        rewind(&mut g, &mut c);
        let w = g.watch.as_ref().unwrap();
        assert_eq!((w.time.kind, w.begin), (Kind::Practice, 1.));
        act(&mut g, &mut c, "viewer skip -1");
        shown(&mut g, &mut c);
        act(&mut g, &mut c, "viewer go");
        assert!(note(&g).starts_with("Going on from"));
        assert_eq!(kind(&g), Kind::Practice, "never worth a time");
        let here = state(&g.player);
        let mut seen = hand.seen.iter();
        assert!(seen.any(|p| state(p)[..6] == here[..6]));
        hand.play(&mut g, &mut c, 1.);
        g.saves.forget_memory();
        g.record.writer.finish();
        act(&mut g, &mut c, "sl_load");
        assert_eq!((state(&g.player), kind(&g)), (here, Kind::Practice));
        hand.play(&mut g, &mut c, 0.1);
        assert_eq!(kind(&g), Kind::Practice);
        act(&mut g, &mut c, "sl_load");
        // Nothing of it is ever kept as a run.
        assert!(g.record_keep().is_err());
        hand.play(&mut g, &mut c, 1.1);
    }
    g.record.writer.finish();
    assert!(!dir.0.join("runs").exists(), "no file of a run");
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_any_recording_can_be_played_on() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("theirs");
    let (mut g, mut c) = begin(&dir);
    c.run("name Someone");
    let mut hand = Hand::new(0);
    fly(&mut hand, &mut g, &mut c, 3);
    let run = g.record.kept_now(&g.player).unwrap();
    let theirs = hand.seen.clone();
    let time = crate::play::record::file::Time {
        seconds: clock(&g),
        ..Default::default()
    };
    let mut faster = Run {
        data: Default::default(),
        ..run.clone()
    };
    for item in run.items().unwrap() {
        let item = match item {
            Item::Rules(mut r) => {
                r[3] *= 1.1;
                Item::Rules(r)
            }
            item => item,
        };
        item.put(faster.data.tail());
    }
    // By the same player, by somebody else, and of another movement.
    for (name, run, worth) in [
        ("Someone", &run, Kind::Segmented),
        ("Else", &run, Kind::Practice),
        ("Someone", &faster, Kind::Practice),
    ] {
        act(&mut g, &mut c, "restart ");
        c.run(&format!("name {name}"));
        hand.play(&mut g, &mut c, 1.);
        g.watch_run(run.clone(), time, run.ticks).unwrap();
        c.open_viewer();
        shown(&mut g, &mut c);
        let w = g.watch.as_mut().unwrap();
        assert!(w.playing && !w.own());
        w.playing = false;
        w.seek(w.end - 70.);
        shown(&mut g, &mut c);
        act(&mut g, &mut c, "viewer go");
        assert!(!g.watching() && note(&g).starts_with("Going on from"));
        assert_eq!(kind(&g), worth, "{name}: {}", note(&g));
        let want = &theirs[theirs.len() - 71];
        assert!(want.speed() > 50., "a moment that moves");
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.1);
        assert!(near(g.player.pos, want.pos), "{name}");
        assert!((clock(&g) - (time.seconds - 70. * 0.015)).abs() < 1e-6);
        hand.play(&mut g, &mut c, 1.);
        assert_eq!(kind(&g), worth);
        if worth == Kind::Segmented {
            assert_eq!(
                state(want)[..6],
                {
                    act(&mut g, &mut c, "sl_load");
                    state(&g.player)
                }[..6]
            );
            hand.play(&mut g, &mut c, 0.5);
            sound(&mut g, 2);
        }
    }
}

#[test]
fn holding_a_key_goes_faster_with_time_and_with_the_length_of_the_run() {
    use super::rate;
    assert_eq!((rate(0., 9000.), rate(2., 9000.)), (30., 600.));
    assert_eq!(rate(9., 5000.), 600.);
    let hour = 240_000.;
    assert!(rate(3., hour) > 1000. && rate(60., hour) == hour / 10.);
}
