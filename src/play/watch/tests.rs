// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Look, Looks};
use crate::{
    console::Console,
    course::Kind,
    play::{
        Game, MOVER, Player,
        record::{
            file::{Item, Run, same},
            tests::{Hand, game},
        },
    },
    scene::{V, add, dot, scale},
};
use std::time::Duration;

fn apart(a: V, b: V) -> f32 {
    let d = add(a, scale(b, -1.));
    dot(d, d).sqrt()
}
fn act(g: &mut Game, c: &mut Console, line: &str) {
    c.actions.push_back(line.into());
    g.actions(c);
}
fn frame(g: &mut Game, c: &mut Console, ms: f64) {
    let _ = g.watch_frame(c, Duration::from_secs_f64(ms / 1000.));
}
fn state(p: &Player) -> [u32; 9] {
    let ([x, y, z], [u, v, w]) = (p.pos, p.vel);
    [x, y, z, u, v, w, p.pitch, p.yaw, p.eye].map(f32::to_bits)
}

/// A segmented run through the hall, and every tick of its final version.
fn flown() -> (Game, Console, Vec<Player>) {
    let mut g = game();
    let mut c = Console::new("surf_anubis", false);
    g.saves.live();
    g.enable_history().unwrap();
    g.record.open("surf_anubis", false);
    g.times.open("surf_anubis", g.record.map_bytes, None);
    g.restart();
    let mut hand = Hand::new(0);
    hand.play(&mut g, &mut c, 1.);
    act(&mut g, &mut c, "sl_save");
    let saved = hand.seen.len();
    hand.play(&mut g, &mut c, 0.3);
    act(&mut g, &mut c, "sl_load");
    hand.seen.truncate(saved);
    hand.play(&mut g, &mut c, 4.);
    let label = &g.course_label;
    assert!(label.contains("finished segmented"), "{label}");
    c.run("-forward");
    let seen = hand.seen;
    g.record.writer.finish();
    (g, c, seen)
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_a_watched_run_shows_each_moment_and_moves_evenly() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let (mut g, mut c, seen) = flown();
    // The writer thread is done, but its results were not collected.
    let run = g.record.last_kept.take().unwrap();
    let time = run.time.unwrap();
    assert_eq!((time.kind, time.segments), (Kind::Segmented, 2));
    g.times.sample("surf_anubis", vec![run.clone()]);
    // Somewhere else, in the middle of something.
    g.restart();
    let mut hand = Hand::new(9_000_000_000);
    hand.play(&mut g, &mut c, 1.1);
    let (live, label) = (state(&g.player), g.course_label.clone());
    act(&mut g, &mut c, &format!("watch 0 {} 0 0", run.ticks));
    assert!(g.watching() && c.watch.open, "{:?}", c.lines.back());
    let start = g.view(&c, 0., 0.);
    assert_eq!(start.eye, {
        let p = f32::from_bits(live[2]) + f32::from_bits(live[8]);
        [f32::from_bits(live[0]), f32::from_bits(live[1]), p]
    });
    while g.watch.as_ref().unwrap().loading().is_some() {
        frame(&mut g, &mut c, 4.);
    }
    let w = g.watch.as_ref().unwrap();
    assert!(!w.drawn && w.playing);
    assert_eq!((w.cuts.len(), w.stages.len()), (1, 1));
    let (from, end) = (w.from, w.end);
    // Every tick is the one the player had, and so are clock and view.
    let first = run.ticks as usize - seen.len();
    for tick in [
        first + 50,
        first + 66,
        first + 67,
        first + 100,
        run.ticks as usize,
    ] {
        g.watch.as_mut().unwrap().seek(tick as f64);
        g.watch.as_mut().unwrap().playing = false;
        frame(&mut g, &mut c, 4.);
        let want = &seen[tick - first - 1];
        assert_eq!(state(&g.player)[..6], state(want)[..6], "tick {tick}");
        // A turn key is spread over the tick after it, as in play.
        let (yaw, was) = (g.player.yaw + g.watch.as_ref().unwrap().turn, want.yaw);
        assert!((yaw - was).abs() < 0.35, "tick {tick}: {yaw} {was}");
        let clock = g.course.as_ref().unwrap().attempt().clock().unwrap();
        let shown = g.watch.as_ref().unwrap().clock()[0];
        assert!((clock - shown).abs() < 0.0151, "{clock} {shown}");
    }
    // Played at an uneven frame rate, no frame moves more than its time.
    act(&mut g, &mut c, "viewer to 0");
    act(&mut g, &mut c, "viewer pause");
    let eye = |g: &Game| g.view(&Console::new("", false), g.render_alpha, 0.);
    frame(&mut g, &mut c, 0.);
    let mut old = eye(&g);
    let mut worst = 0f32;
    let mut n = 0u32;
    while g.watch.as_ref().unwrap().playing {
        n += 1;
        let ms = 2. + f64::from(n % 5) * 1.7;
        frame(&mut g, &mut c, ms);
        let new = eye(&g);
        let most = g.player.speed().max(g.prev.speed()).max(30.) * ms as f32 / 1000.;
        let step = apart(new.eye, old.eye) - (new.eye[2] - old.eye[2]).abs();
        worst = worst.max(step / most.max(0.05));
        let turned = super::wrap(new.yaw - old.yaw).abs();
        assert!(turned < 4., "{turned} degrees in {ms} ms");
        old = new;
        assert!(n < 5000);
    }
    assert!(worst < 1.35, "{worst} times as far as its speed");
    let w = g.watch.as_ref().unwrap();
    assert_eq!((w.at, w.clock()), (end, [time.seconds; 2]));
    assert!(end - from > 60.);
    let finish = seen.last().unwrap();
    assert!(apart(add(finish.pos, [0., 0., finish.eye]), old.eye) < 1e-3);
    // The line leads from the clock's start to the finish.
    let line = &g.run_line.as_ref().unwrap().1;
    assert!(same(*line.points.last().unwrap(), finish.pos));
    assert!(line.breaks.is_empty() && line.points.len() > 30);
    // Around it with the mouse and away with the keys: nothing of that may
    // reach the player's own try or its recording.
    c.watch.look = true;
    hand.play(&mut g, &mut c, 0.2);
    frame(&mut g, &mut c, 100.);
    c.watch.look = false;
    c.run("-forward");
    let away = g.view(&c, g.render_alpha, 0.);
    assert!(apart(away.eye, old.eye) > 50. && away.yaw != old.yaw);
    // Back to where it was, to the bit; the try goes on in a new part.
    act(&mut g, &mut c, "viewer close");
    assert!(!g.watching() && !c.watch.open);
    assert_eq!(state(&g.player), live);
    assert_eq!(
        g.course_label,
        label.replace("running", "running segmented")
    );
    hand.play(&mut g, &mut c, 0.3);
    let going = g.record.kept_now(&g.player).unwrap();
    assert_eq!(going.cuts.len(), 1);
    assert!(g.replay_run(going).is_ok());
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_a_run_of_another_movement_is_drawn_from_its_path() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let (mut g, mut c, seen) = flown();
    let run = g.record.last_kept.take().unwrap();
    // As if walking had become a little faster since.
    let mut other = Run {
        data: Default::default(),
        ..run.clone()
    };
    for item in run.items().unwrap() {
        match item {
            Item::Rules(mut r) => {
                r[3] *= 1.1;
                Item::Rules(r)
            }
            item => item,
        }
        .put(other.data.tail());
    }
    g.times.sample("surf_anubis", vec![other]);
    act(&mut g, &mut c, &format!("watch 0 {} 0 0", run.ticks));
    while g.watch.as_ref().unwrap().loading().is_some() {
        frame(&mut g, &mut c, 4.);
    }
    assert!(g.watch.as_ref().unwrap().drawn);
    let first = run.ticks as usize - seen.len();
    for tick in [first + 60, first + 100, run.ticks as usize] {
        g.watch.as_mut().unwrap().seek(tick as f64);
        frame(&mut g, &mut c, 0.);
        let want = &seen[tick - first - 1];
        assert!(same(g.player.pos, want.pos), "tick {tick}");
        assert!((g.player.speed() - want.speed()).abs() < 8., "tick {tick}");
    }
    let clock = g.course.as_ref().unwrap().attempt().clock().unwrap();
    assert!((clock - run.time.unwrap().seconds).abs() < 1e-6);
    // Damage ends the viewer, never the game.
    let mut bad = run.clone();
    bad.data.truncate(run.data.len() / 2);
    g.times.sample("surf_anubis", vec![bad]);
    act(&mut g, &mut c, &format!("watch 0 {} 0 0", run.ticks));
    for _ in 0..100 {
        frame(&mut g, &mut c, 4.);
    }
    assert!(!g.watching() && c.board.open && c.board.note.is_some());
}

#[test]
fn the_view_glides_between_samples_and_jumps_only_where_the_player_did() {
    let mut w = Looks(vec![Look {
        at: 0.,
        angles: [0., 170.],
    }]);
    w.add(1., [0., 176.]);
    w.add(1.5, [2., -178.]);
    let near = |a: [f32; 2], b: [f32; 2]| {
        (a[0] - b[0]).abs() < 1e-3 && super::wrap(a[1] - b[1]).abs() < 1e-3
    };
    assert!(near(w.at(1.25), [1., 179.]), "through 180");
    w.step(3., [2., 90.]);
    assert!(near(w.at(2.999), [2., -178.]));
    assert!(near(w.at(3.), [2., 90.]));
    // A rested hand does not creep towards its next movement.
    w.add(40., [2., 80.]);
    assert!(near(w.at(38.9), [2., 90.]));
    assert!(near(w.at(39.5), [2., 85.]));
    assert!(near(w.at(99.), [2., 80.]));
    // 8000 a second are kept at about a thousand, and never late.
    let n = w.0.len();
    for i in 0..8000 {
        let at = 41. + f64::from(i) / 120.;
        w.add(at, [0., i as f32 * 0.01]);
        assert!(near(w.at(at), [0., i as f32 * 0.01]));
    }
    let kept = w.0.len() - n;
    assert!((500..1300).contains(&kept), "{kept}");
}
