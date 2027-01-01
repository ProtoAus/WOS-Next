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
    replay::{
        Move,
        flight::{self, controls},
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
    let attempt = g.course.as_ref().unwrap().attempt();
    if attempt.running() && attempt.kinds().contains(&Kind::Clean) {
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
    assert!(note(&g).starts_with("Saving #1"));
    g.record.writer.finish();
    g.new_times(&mut c);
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
fn rewind_protects_a_clean_stage_on_a_segmented_run() {
    use super::confirm_rewind;
    assert!(confirm_rewind(true, false, true, false));
    assert!(!confirm_rewind(true, false, true, true));
    assert!(!confirm_rewind(false, true, true, false));
    assert!(!confirm_rewind(true, false, false, false));
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_rewind_protects_a_new_clean_try_even_when_showing_the_previous_one() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("again-confirm");
    let (mut g, mut c) = begin(&dir);
    let mut hand = Hand::new(0);
    hand.play(&mut g, &mut c, 4.);
    act(&mut g, &mut c, "restart ");
    hand.play(&mut g, &mut c, 1.5);
    assert!((0.5..5.).contains(&clock(&g)) && kind(&g) == Kind::Clean);
    // Even within the two-second confirmation window, a restart is a new try.
    act(&mut g, &mut c, "rewind ");
    assert!(!g.watching() && note(&g).contains("again"));
    act(&mut g, &mut c, "restart ");
    hand.play(&mut g, &mut c, 1.5);
    let before = (state(&g.player), clock(&g));
    act(&mut g, &mut c, "rewind ");
    assert!(!g.watching() && note(&g).contains("again"));
    assert_eq!((state(&g.player), clock(&g)), before);
    assert_eq!(kind(&g), Kind::Clean);
    act(&mut g, &mut c, "rewind ");
    shown(&mut g, &mut c);
    assert!(!g.watch.as_ref().unwrap().tries[0].now);
    key(&mut g, &mut c, 2, "Escape", 41);
    assert_eq!((state(&g.player), clock(&g)), before);
    assert_eq!(kind(&g), Kind::Segmented);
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
        // Cold load: reconstruct the moment using only the on-disk pair.
        g.record.writer.finish();
        g.saves.open_in("surf_anubis", &dir.0.join("saves"));
        act(&mut g, &mut c, "sl_load");
        assert!(near(g.player.pos, want.pos));
        assert_eq!(
            g.course.as_ref().unwrap().attempt().kinds(),
            [worth; 2],
            "{name}: after reopening"
        );
        hand.play(&mut g, &mut c, 0.1);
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
        } else {
            hand.play(&mut g, &mut c, 1.5);
            assert_eq!(kind(&g), Kind::Practice);
            assert!(g.record.last_kept.is_none());
        }
    }
}

/// The whole course as a new start of the game has it. The world is another one
/// each time: nothing but the files is left of the time before.
fn start_game(dir: &Folder) -> (Game, Console) {
    let map = "surf_anubis";
    let mut g = Game::new(crate::pack::MAP, None).unwrap();
    g.points = crate::maps::viewpoints(&crate::maps::open(map).unwrap()).unwrap();
    let maps = crate::paths::maps();
    g.course = Some(crate::course::Course::load(&maps, map).unwrap());
    g.saves.open_in(map, &dir.0.join("saves"));
    g.enable_history().unwrap();
    g.record.open(map, false);
    g.record.dir = Some(dir.0.join("runs"));
    g.record.map_bytes = g.saves.map_bytes;
    g.place(0, 1, false).unwrap();
    (g, Console::new(map, false))
}
fn quit(mut g: Game) {
    g.record.writer.finish();
}
fn control(g: &mut Game, c: &mut Console, m: Move) {
    controls(c, m);
    [g.player.pitch, g.player.yaw] = m.view();
    g.tick(c);
}
/// Everything of a moment that a tick, a picture or the timer knows.
fn moment(g: &Game) -> ([u32; 10], String) {
    let a = g.course.as_ref().unwrap().attempt();
    (state(&g.player), a.text())
}

/// On a ramp, or the map still owes a push: a position says least about these.
fn hard(g: &Game) -> bool {
    g.player.boarding != 0 || !crate::play::record::carried().1
}

/// Saved in the middle of something, quit, begun again, back to before it and
/// another way, quit again, and on to the finish: every tick is the one of the
/// same run without a break, and its input alone leads to the same time.
/// `off`: where the first evening leaves the way, and by how much it turns.
fn evenings(
    name: &str,
    start: &dyn Fn(&Folder) -> (Game, Console),
    way: &[Move],
    off: usize,
    turn: f32,
) -> Vec<u8> {
    let dir = Folder::new(name);
    // In one go.
    let (mut g, mut c) = start(&dir);
    let mut one = vec![];
    for &m in way {
        control(&mut g, &mut c, m);
        one.push(moment(&g));
    }
    let whole = g.record.last_kept.take().expect("it reaches the finish");
    assert!(whole.lead.is_some());
    quit(g);

    // The first evening: a bit off the line.
    let (mut g, mut c) = start(&dir);
    way[..off].iter().for_each(|m| control(&mut g, &mut c, *m));
    let mut i = off;
    while i < off + 15 || !hard(&g) {
        control(&mut g, &mut c, way[i].turned(turn));
        i += 1;
    }
    act(&mut g, &mut c, "sl_save");
    let saved = moment(&g);
    assert!(!one.contains(&saved), "it is another way");
    let after = 40;
    let future = |g: &mut Game, c: &mut Console| {
        let fly = way[i..i + after].iter().map(|m| {
            control(g, c, m.turned(turn));
            moment(g)
        });
        fly.collect::<Vec<_>>()
    };
    let seen = future(&mut g, &mut c);
    quit(g);

    // The second one: it goes on from there, then back to before the mistake.
    let (mut g, mut c) = start(&dir);
    act(&mut g, &mut c, "sl_load");
    assert_eq!(moment(&g), saved);
    assert_eq!(future(&mut g, &mut c), seen);
    rewind(&mut g, &mut c);
    let w = g.watch.as_mut().unwrap();
    w.seek(w.at - (i + after - off) as f64 - 5.);
    shown(&mut g, &mut c);
    act(&mut g, &mut c, "viewer go");
    let go = one.iter().position(|m| *m == moment(&g));
    let go = go.expect("a moment of the run in one go") + 1;
    assert!(go < off);
    let mut i = go;
    while i < off + 20 || !hard(&g) {
        control(&mut g, &mut c, way[i]);
        assert_eq!(moment(&g), one[i], "tick {i} of the second evening");
        i += 1;
    }
    act(&mut g, &mut c, "sl_save");
    quit(g);

    // The third one.
    let (mut g, mut c) = start(&dir);
    act(&mut g, &mut c, "sl_load");
    for i in i..way.len() {
        control(&mut g, &mut c, way[i]);
        assert_eq!(moment(&g), one[i], "tick {i} of the third evening");
    }
    let broken = g.record.last_kept.take().expect("the same finish");
    let [a, b] = [&whole, &broken].map(|r| r.time.unwrap());
    assert_eq!((a.kind, b.kind), (Kind::Clean, Kind::Segmented));
    assert_eq!(a.seconds, b.seconds);
    // What was left behind is as good as ever.
    act(&mut g, &mut c, "sl_load 1");
    assert_eq!(moment(&g), saved);
    act(&mut g, &mut c, "sl_load 1");
    let [a, b] = [whole, broken].map(|run| {
        // As a file, like anybody else's.
        let path = dir.0.join("one.run");
        run.write(&path).unwrap();
        g.export(Run::read(&path).unwrap(), None).unwrap()
    });
    // The first load is on the part that was taken back.
    assert_eq!((a.segments, b.segments), (1, 3));
    assert!(a.tape.inputs == b.tape.inputs, "the same line of input");
    assert_eq!(a.tape.inputs.len(), way.len());
    assert_eq!(a.tape.elapsed_ticks, b.tape.elapsed_ticks);
    let bytes = b.tape.encode().unwrap();
    if name == "evenings" {
        // The last one.run is the segmented export. Check the file-writing
        // path used by the CLI, including its separate, declared part count.
        let path = dir.0.join("finished.wosc");
        let from = dir.0.join("one.run");
        let summary = g.export_run(&from, &path, None).unwrap();
        assert_eq!(summary, "exported route=main ticks=2967 segments=3");
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(g.export_run(&from, &path, None).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    quit(g);
    #[cfg(feature = "checker")]
    if name == "evenings" {
        use wosnext::{checker::Checker, commands::Tape};
        let tape = Tape::decode(&bytes).unwrap();
        let mut checker = Checker::open(&crate::paths::maps(), tape.map).unwrap();
        let done = checker.verify_observed(&tape, |i, _, p, course| {
            let now = (state(p), course.attempt().text());
            assert_eq!(now, one[i], "checked tick {i}");
            Ok(())
        });
        assert_eq!(done.unwrap().elapsed_ticks, tape.elapsed_ticks);
    }
    bytes
}

#[test]
#[ignore = "requires local Anubis fixtures, zones, approach and private movement QA pack"]
fn practice_a_run_over_three_evenings_is_the_run_in_one_go() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    // The wait is longer than a recording keeps.
    let mut way = vec![flight::IDLE; 900];
    way.extend(flight::main().unwrap());
    let bytes = evenings("evenings", &start_game, &way, 2300, 1.5);
    // For whoever checks files like it, on this computer only.
    if let Some(path) = std::env::var_os("WOS_EXPORT_FIXTURE") {
        let mut file = std::fs::File::create_new(path).unwrap();
        std::io::Write::write_all(&mut file, &bytes).unwrap();
    }
}

/// Stages as people really fly them: one after another without a restart, on the
/// way through the main run, begun again in it, and in a run given up later.
/// Each has the time the game showed, and nothing around it can be changed.
#[test]
#[ignore = "requires local Anubis fixtures, zones, approach and private movement QA pack"]
fn practice_stages_on_the_way_and_begun_again_can_be_checked() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let main = flight::main().unwrap();
    // Where stage one is done, and stages two and three from a stand.
    let (one, rest) = main.split_at(125 + 854);
    let two = &rest[..1946 - 854];
    let mut three = vec![flight::IDLE];
    three.extend_from_slice(&rest[1946 - 854..]);
    let lost = vec![flight::IDLE.forward(); 90];
    let given_up = [one, &lost[..]].concat();
    // Off the edge, back in the start by the map, a rest there, and then well.
    let mut fallen = vec![];
    let dir = Folder::new("stages-fall");
    let (mut g, mut c) = start_game(&dir);
    g.place(0, 1, true).unwrap();
    while g.player.teleports == 0 {
        assert!(fallen.len() < 2000, "at {:?}", g.player.pos);
        fallen.push(flight::IDLE.forward());
        control(&mut g, &mut c, fallen[fallen.len() - 1]);
    }
    quit(g);
    fallen.extend(vec![flight::IDLE; 300]);
    fallen.extend_from_slice(one);
    // Alone, stage two takes these keys 1006 ticks and stage three 900. In a full
    // run a stage's clock starts as the feet leave the box, not the whole body.
    // Main or stage one, the parts with a restart between them, and then from
    // which of the runs which stage has how many ticks (0: only what it shows).
    type Case<'a> = (
        &'a str,
        bool,
        Vec<&'a [Move]>,
        Vec<(usize, Option<usize>, u32)>,
    );
    let cases: [Case; 5] = [
        (
            "after another",
            true,
            vec![&main],
            vec![(0, None, 854), (1, None, 0), (2, None, 0)],
        ),
        (
            "on the way",
            false,
            vec![&main],
            vec![
                (0, None, 2967),
                (0, Some(1), 854),
                (0, Some(2), 0),
                (0, Some(3), 0),
            ],
        ),
        (
            "begun again",
            false,
            vec![&given_up, two, &three],
            vec![
                (0, None, 0),
                (0, Some(1), 854),
                (0, Some(2), 1013),
                (0, Some(3), 904),
            ],
        ),
        ("given up", false, vec![&given_up], vec![(0, Some(1), 854)]),
        ("after a fall", true, vec![&fallen], vec![(0, None, 854)]),
    ];
    for (name, single, parts, wanted) in cases {
        let dir = Folder::new("stages");
        let (mut g, mut c) = start_game(&dir);
        g.place(0, 1, single).unwrap();
        let mut seen = vec![];
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                g.restart();
            }
            for &m in *part {
                control(&mut g, &mut c, m);
                seen.push(moment(&g));
            }
        }
        quit(g);
        let folder = std::fs::read_dir(dir.0.join("runs")).unwrap();
        let mut found = folder.map(|f| f.unwrap().path()).collect::<Vec<_>>();
        found.retain(|f| f.extension().is_some_and(|e| e == "run"));
        let mut runs = found
            .iter()
            .map(|f| Run::read(f).unwrap())
            .collect::<Vec<_>>();
        runs.sort_by_key(|r| r.time.map_or(0, |t| t.leg.1));
        let expected = wanted.iter().map(|w| w.0).max().unwrap() + 1;
        assert_eq!(runs.len(), expected, "{name}: {found:?}");
        for (i, stage, ticks) in wanted {
            let what = format!("{name}, run {i}, stage {stage:?}");
            let run = runs[i].clone();
            let split = run.splits.iter().find(|s| Some(s.time.leg.1) == stage);
            let shown = split.map(|s| s.time).or(run.time).unwrap();
            assert_eq!(shown.kind, Kind::Clean, "{what}");
            let (mut g, _) = start_game(&dir);
            let made = g
                .export(run, stage)
                .unwrap_or_else(|e| panic!("{what}: {e}"));
            quit(g);
            let tape = made.tape;
            assert_eq!(
                shown.seconds,
                f64::from(tape.elapsed_ticks) * f64::from(0.015f32)
            );
            assert!(
                ticks == 0 || ticks == tape.elapsed_ticks,
                "{what}: {}",
                tape.elapsed_ticks
            );
            // From the route's own start to its finish it is what it always was.
            let in_one = name == "on the way" || name == "after another";
            let plain = i == 0 && stage.is_none() && in_one;
            assert_eq!(tape.from.is_none(), plain, "{what}");
            #[cfg(feature = "checker")]
            verify(&what, tape, &seen);
        }
        assert_eq!(seen.len(), parts.iter().map(|p| p.len()).sum::<usize>());
    }
    // A stage that was not done has no line.
    let dir = Folder::new("stages-none");
    let (mut g, mut c) = start_game(&dir);
    given_up.iter().for_each(|&m| control(&mut g, &mut c, m));
    g.restart();
    g.place(0, 1, false).unwrap();
    quit(g);
    let runs = std::fs::read_dir(dir.0.join("runs")).unwrap();
    let mut runs = runs.map(|f| f.unwrap().path());
    let run = Run::read(&runs.next().unwrap()).unwrap();
    let (mut g, _) = start_game(&dir);
    for stage in [None, Some(2), Some(9)] {
        assert!(g.export(run.clone(), stage).is_err(), "{stage:?}");
    }
    quit(g);
}

/// The checker sees every tick as it was, and takes nothing else for this time.
#[cfg(feature = "checker")]
fn verify(what: &str, tape: wosnext::commands::Tape, seen: &[([u32; 10], String)]) {
    use wosnext::{
        checker::Checker,
        commands::{Route, Tape},
    };
    let again = |t: &Tape| Tape::decode(&t.encode().unwrap()).unwrap();
    let mut checker = Checker::open(&crate::paths::maps(), tape.map).unwrap();
    let mut n = 0;
    let done = checker.verify_observed(&again(&tape), |i, _, p, course| {
        let now = (state(p), course.attempt().text());
        assert_eq!(now, seen[i], "{what}: checked tick {i}");
        n += 1;
        Ok(())
    });
    let done = done.unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!(
        (done.elapsed_ticks, n),
        (tape.elapsed_ticks, tape.inputs.len())
    );
    let mut refused = |why: &str, change: &dyn Fn(&mut Tape)| {
        let mut bad = again(&tape);
        change(&mut bad);
        // Refused as a file already, or flown and not accepted.
        let read = bad.encode().and_then(|b| Tape::decode(&b));
        let done = read.and_then(|t| checker.verify(&t));
        assert!(done.is_err(), "{what}: {why}");
    };
    refused("a tick faster", &|t| t.elapsed_ticks -= 1);
    refused("before its finish", &|t| _ = t.inputs.pop());
    refused("after its finish", &|t| t.inputs.push(t.inputs[0]));
    if tape.from.is_none() {
        return;
    }
    refused("another way to begin", &|t| {
        t.from = Some(Route::stage(2).unwrap())
    });
    // The main run and stage one begin at the same place.
    if tape.route != Route::stage(1).unwrap() {
        refused("not from its own start", &|t| t.from = None);
    }
    refused("begun again at the end", &|t| {
        let last = t.inputs.last_mut().unwrap();
        *last = last.after_restart();
    });
    for n in 0..=3 {
        let other = if n == 0 {
            Route::MAIN
        } else {
            Route::stage(n).unwrap()
        };
        // The last stage and the main run end on the same tick.
        if other != tape.route {
            refused("another route", &|t| t.route = other);
        }
    }
}

/// The map's boosts are all far from the way through the main course, so this
/// one is a short course through one of them.
#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_three_evenings_with_a_save_in_the_middle_of_a_boost() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let bsp = std::fs::read(crate::maps::find("surf_anubis").unwrap().1).unwrap();
    let [x, y, z] = crate::play::saves::tests::pushes(&bsp)[2];
    // Out of the start at once, and half a second later down into the boost.
    let from = [x - 335., y, z + 20.];
    let start = |dir: &Folder| {
        let (mut g, c) = start_game(dir);
        let above = [from[0] + 35., y, z + 380.];
        g.points = vec![
            ("hall".into(), above, [0.; 3]),
            ("hall2".into(), above, [0.; 3]),
        ];
        g.course = Some(walk(from, from[0] + 900., "hall"));
        g.place(0, 1, false).unwrap();
        (g, c)
    };
    let mut way = vec![flight::IDLE.forward(); 400];
    // Up to its finish.
    let dir = Folder::new("boost-length");
    let (mut g, mut c) = start(&dir);
    let mut boost = None;
    let end = way.iter().enumerate().position(|(i, &m)| {
        control(&mut g, &mut c, m);
        if !crate::play::record::carried().1 {
            boost.get_or_insert((i, g.player.pos, g.player.vel));
        }
        g.course.as_ref().unwrap().finished()
    });
    quit(g);
    way.truncate(end.expect("it reaches the finish") + 1);
    evenings("boost", &start, &way, boost.unwrap().0 - 20, 20.);
}

#[test]
fn holding_a_key_goes_faster_with_time_and_with_the_length_of_the_run() {
    use super::rate;
    assert_eq!((rate(0., 9000.), rate(2., 9000.)), (30., 600.));
    assert_eq!(rate(9., 5000.), 600.);
    let hour = 240_000.;
    assert!(rate(3., hour) > 1000. && rate(60., hour) == hour / 10.);
}
