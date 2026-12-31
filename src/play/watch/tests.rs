// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Watch,
    flown::{Look, Looks},
};
use crate::{
    console::Console,
    course::{Kind, display_tests::walk},
    input::Input,
    play::{
        Game, MOVER, Player,
        record::{
            LIVE_FILE,
            file::{Item, Run, Time, same},
            snap::Snap,
            tests::{Hand, game},
        },
    },
    scene::{V, add, dot, scale},
    video::Event,
};
use std::{sync::Arc, time::Duration};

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
    assert!(same(*line[0].points.last().unwrap(), finish.pos));
    assert!(line.len() == 1 && line[0].breaks.is_empty() && line[0].points.len() > 30);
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

/// Round and round the hall for as long as it takes, at `rate` mouse reports a
/// second, jumping now and then. The clock runs all the time.
struct Lap {
    q: Input,
    at: u64,
    seed: u64,
    from: V,
    rate: u64,
}
impl Lap {
    fn new(g: &mut Game, rate: u64) -> Self {
        let from = g.player.pos;
        g.course = Some(walk(from, from[0] + 50_000., "hall"));
        Self {
            q: Input::new(0),
            at: 0,
            seed: 1,
            from,
            rate,
        }
    }
    fn chance(&mut self, n: u64) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed % n
    }
    fn go(&mut self, g: &mut Game, c: &mut Console, seconds: u64, mut seen: impl FnMut(&Game)) {
        let end = self.at + seconds * 1_000_000_000;
        let step = 1_000_000_000 / self.rate;
        let mut events = vec![];
        let key = |at, kind, name, code| {
            let mut e = Event::sample(at, kind, name);
            (e.key, e.device) = (code, 3);
            e
        };
        let mut space = false;
        while self.at < end {
            // Around a point well past the start, to the left.
            let p = g.player;
            let off = [self.from[0] + 330. - p.pos[0], self.from[1] - p.pos[1]];
            let away = off[0].hypot(off[1]);
            let wish =
                off[1].atan2(off[0]).to_degrees() - 90. + ((away - 130.) * 0.6).clamp(-60., 90.);
            let turn = super::wrap(wish - p.yaw).clamp(-6., 6.);
            // Half a sensitivity times m_yaw of 0.022: 90 counts a degree.
            let counts = -turn * 90.;
            let n = 4_000_000 / step;
            for _ in 0..n {
                let dx = counts / n as f32 + self.chance(5) as f32 * 0.5 - 1.;
                let dy = self.chance(3) as f32 - 1. - (p.pitch * 0.5).clamp(-1., 1.);
                self.at += step - 4000 + self.chance(9) * 1000;
                let mut e = Event::sample(self.at, 5, "");
                e.device = 7;
                (e.dx, e.dy) = (dx.round(), dy.round());
                events.push(e);
            }
            if self.chance(60) == 0 {
                space = !space;
                events.push(key(self.at, if space { 2 } else { 3 }, "Space", 44));
            }
            let mut due = events.drain(..);
            self.q.poll(|| due.next());
            drop(due);
            self.q.frame(self.at, c, g, false, |g, c| {
                g.tick(c);
                seen(g);
                true
            });
            // The first jump lets go of the forward key.
            if g.player.speed() < 100. && self.chance(20) == 0 {
                events.push(key(self.at, 3, "W", 26));
                events.push(key(self.at, 2, "W", 26));
            }
        }
    }
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_a_long_run_plays_at_once_and_is_all_there() {
    const MINUTES: u64 = 15;
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("wosnext-long-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut g = game();
    let mut c = Console::new("surf_anubis", false);
    g.saves.open_in("surf_anubis", &dir.join("saves"));
    g.record.open("surf_anubis", false);
    g.record.dir = Some(dir.join("runs"));
    let mut lap = Lap::new(&mut g, 8000);
    g.restart();
    let mut seen = vec![];
    for _ in 0..MINUTES {
        lap.go(&mut g, &mut c, 60, |g| seen.push(g.player));
        act(&mut g, &mut c, "sl_save");
        assert_eq!(g.saves.note().map(|n| n.1), Some(false));
    }
    let walked = seen.iter().filter(|p| p.speed() > 100.).count();
    assert!(walked > seen.len() * 3 / 4, "{walked} of {}", seen.len());
    let clock = g.course.as_ref().unwrap().attempt().clock().unwrap();
    g.record_keep().unwrap();
    g.record.writer.finish();
    // One copy of what they share, though each save has all of it.
    let size = |dir: &std::path::Path| {
        let files = std::fs::read_dir(dir).unwrap().flatten();
        let sizes = files.map(|e| e.metadata().unwrap());
        sizes.filter(|m| m.is_file()).map(|m| m.len()).sum::<u64>()
    };
    let saves = dir.join("saves/surf_anubis");
    let once = size(&dir.join("runs")) + size(&dir.join("runs/parts"));
    assert!(size(&saves.join("parts")) < once * 5 / 4, "{once}");
    // Beside the copy that is there in case of a crash.
    let runs = std::fs::read_dir(dir.join("runs")).unwrap().flatten();
    let mut runs = runs.map(|e| e.path()).filter(|p| p.is_file());
    let path = runs.find(|p| !p.ends_with(LIVE_FILE)).unwrap();
    // As after a new start of the game.
    g.saves.forget_memory();
    act(&mut g, &mut c, "sl_load 7");
    let on = g.record.kept_now(&g.player).unwrap();
    assert_eq!(
        on.ticks as usize,
        g.saves.list[6].head.tape.unwrap().1 as usize
    );
    act(&mut g, &mut c, "sl_delall");
    act(&mut g, &mut c, "sl_delall");
    g.record.writer.finish();
    assert!(!saves.join("parts").exists());

    let run = Run::read(&path).unwrap();
    let ticks = run.ticks;
    // One about every minute, and all of them where they say.
    let steps = run
        .snaps
        .array_windows::<2>()
        .map(|[a, b]| b.ticks - a.ticks);
    assert!(run.snaps[0].ticks < 4500 && steps.max().unwrap() < 4500);
    assert!(run.snaps.last().unwrap().ticks > ticks - 4500);
    let said = g.replay_run(run.clone());
    assert!(said.is_ok(), "{said:?}");
    let before = seen.len() - ticks as usize;
    let from = ticks - (clock / 0.015).round() as u32;
    let time = |ticks: u32| Time {
        seconds: f64::from(ticks) * 0.015,
        ..Time::default()
    };
    let shows = |g: &mut Game, c: &mut Console, tick: u32| {
        let w = g.watch.as_mut().unwrap();
        w.playing = false;
        w.seek(f64::from(tick));
        for _ in 0..4000 {
            frame(g, c, 4.);
            let w = g.watch.as_ref().unwrap();
            if w.posed == Some(w.at) {
                break;
            }
        }
        let want = &seen[before + tick as usize - 1];
        assert_eq!(state(&g.player)[..6], state(want)[..6], "tick {tick}");
        // A stage has a clock of its own.
        let clock = g.course.as_ref().unwrap().attempt().clock().unwrap();
        let w = g.watch.as_ref().unwrap();
        let off = clock - w.clock()[0];
        assert!(w.from > 1000. || off.abs() < 0.0151, "tick {tick}: {off}");
    };
    let reached = |w: &Watch| w.prepared().next().unwrap()[1];
    // Every seventh moment, as the HUD has it, and the view between two ticks.
    let all = |w: &mut Watch| {
        let ticks = (from + 200..ticks).step_by(7);
        let moment = ticks.map(|t| {
            let i = w.part(t);
            let s = w.parts[i].sample(t).unwrap();
            let snap = Snap {
                player: s.player,
                local: s.local,
                ..Snap::default()
            };
            let at = f64::from(t) + 0.37;
            let i = w.part(t + 1);
            (snap.text(), w.parts[i].looks.at(at))
        });
        moment.collect::<Vec<_>>()
    };
    let mut flown_through = vec![];
    // Without snapshots, as recordings were before, and with them.
    for old in [true, false] {
        let mut run = run.clone();
        if old {
            run.snaps.clear();
        }
        g.watch_run(run.clone(), time(ticks - from), ticks).unwrap();
        frame(&mut g, &mut c, 4.);
        let w = g.watch.as_ref().unwrap();
        assert!(w.loading().is_none() && reached(w) < w.end * 0.1, "at once");
        // It plays on while the rest is prepared, and every moment is right.
        for _ in 0..200 {
            frame(&mut g, &mut c, 4.);
        }
        let w = g.watch.as_ref().unwrap();
        assert!(!w.all() && w.at > w.begin + 45., "{}", w.at);
        shows(&mut g, &mut c, 400);
        // What is not there yet comes when it is; until then the picture stays.
        let far = ticks * 2 / 3;
        let w = g.watch.as_mut().unwrap();
        w.seek(f64::from(far));
        assert!(reached(w) < f64::from(far));
        let still = state(&g.player);
        w.idle = Duration::ZERO;
        frame(&mut g, &mut c, 4.);
        let w = g.watch.as_ref().unwrap();
        if w.posed != Some(w.at) {
            assert_eq!(state(&g.player), still);
        }
        shows(&mut g, &mut c, far);
        let w = g.watch.as_ref().unwrap();
        assert!(!w.all());
        // Flown to from the last snapshot before it, and the rest still open.
        let parts = w.prepared().collect::<Vec<_>>();
        assert_eq!(parts.len(), if old { 1 } else { 2 });
        if !old {
            assert!(parts[0][1] < parts[1][0] && parts[1][0] > f64::from(far - 5000));
            assert!(parts[1][1] < f64::from(far + 200), "{parts:?}");
        }
        shows(&mut g, &mut c, 700);
        shows(&mut g, &mut c, far - 100);
        shows(&mut g, &mut c, far - 9000);
        shows(&mut g, &mut c, far - 9100);
        // Paused all the while: neither the clock nor anything else may move.
        let paused = g.course.as_ref().unwrap().attempt().clock();
        while !g.watch.as_ref().unwrap().all() {
            frame(&mut g, &mut c, 40.);
            assert_eq!(g.course.as_ref().unwrap().attempt().clock(), paused);
        }
        // Also where one stretch ends and the next begins.
        let w = g.watch.as_ref().unwrap();
        let seams = w.parts.iter().skip(1).map(|p| p.first).collect::<Vec<_>>();
        // At least one for the end and one for the middle.
        assert!(if old {
            seams.is_empty()
        } else {
            seams.len() >= 2
        });
        let seams = seams.iter().flat_map(|&s| [s - 1, s, s + 1, s + 2]);
        let plain = [ticks, 300, ticks / 2, ticks / 2 + 1, ticks - 1, 511, 513];
        for tick in plain.into_iter().chain(seams) {
            shows(&mut g, &mut c, tick);
        }
        let w = g.watch.as_mut().unwrap();
        let done = w.prepared().collect::<Vec<_>>();
        assert_eq!((done[0][0], done.last().unwrap()[1]), (w.begin, w.end));
        assert!(done.array_windows::<2>().all(|[a, b]| a[1] == b[0]));
        let size = |p: &super::Part| p.samples.size() + p.looks.0.size();
        let size = w.parts.iter().map(size).sum::<usize>();
        // The end of each stretch is not packed.
        assert!(size < MINUTES as usize * 1_250_000, "{size} bytes");
        flown_through.push(all(w));
        // The line leads from the first moment to the last, without a gap.
        let mut line = g.run_line.as_ref().unwrap().1.iter().collect::<Vec<_>>();
        line.sort_by_key(|l| l.ticks);
        let at = |tick: u32| seen[before + tick as usize - 1].pos;
        assert!(apart(line[0].points[0], at(from + 1)) < 1e-3);
        assert!(same(
            *line.last().unwrap().points.last().unwrap(),
            at(ticks)
        ));
        for two in line.array_windows::<2>() {
            let [a, b] = [two[0].points.last(), two[1].points.first()];
            assert!(apart(*a.unwrap(), *b.unwrap()) < 1.);
        }
    }
    let [old, new] = &flown_through[..] else {
        panic!()
    };
    for (i, (a, b)) in old.iter().zip(new).enumerate() {
        assert_eq!(a.0, b.0, "moment {i} of {}", old.len());
        // Of 8000 looks a second each stretch keeps its own thousand.
        let near = a.1.iter().zip(b.1).all(|(a, b)| (a - b).abs() < 0.1);
        assert!(near, "moment {i}: {:?} {:?}", a.1, b.1);
    }
    // A stage near the end: at once from a snapshot, else flown to first, and
    // not to the end of the run.
    let stage = |run: Run, g: &mut Game, c: &mut Console| {
        g.watch_run(run, time(3000), ticks - 2000).unwrap();
        let (mut old, mut frames) = (0., 0);
        while let Some(done) = g.watch.as_ref().unwrap().loading() {
            assert!((old..=1.).contains(&done), "{old} {done}");
            old = done;
            frames += 1;
            frame(g, c, 4.);
        }
        shows(g, c, ticks - 4000);
        let w = g.watch.as_ref().unwrap();
        (frames, w.snaps)
    };
    let (quick, snaps) = stage(run.clone(), &mut g, &mut c);
    let mut old = run.clone();
    old.snaps.clear();
    let (slow, _) = stage(old, &mut g, &mut c);
    assert!(quick * 3 < slow && snaps, "{quick} {slow}");
    // Snapshots of something else: all of it from the start, and right.
    let mut wrong = run.clone();
    for s in &mut wrong.snaps {
        Arc::make_mut(s).player.vel[0] += 40.;
    }
    let (frames, snaps) = stage(wrong.clone(), &mut g, &mut c);
    assert!(frames > quick * 3 && !snaps, "{frames} {quick}");
    let mut lost = run;
    for s in &mut lost.snaps {
        Arc::make_mut(s).at += 1;
    }
    g.watch_run(lost.clone(), time(ticks - from), ticks)
        .unwrap();
    shows(&mut g, &mut c, 500);
    shows(&mut g, &mut c, ticks * 2 / 3);
    assert!(!g.watch.as_ref().unwrap().snaps);
    act(&mut g, &mut c, "viewer close");
    // Whoever checks such a run is told.
    for run in [wrong, lost] {
        let said = g.replay_run(run).unwrap_err().to_string();
        assert!(said.contains("snapshot"), "{said}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_view_glides_between_samples_and_jumps_only_where_the_player_did() {
    let mut w = Looks::default();
    w.0.push(Look {
        at: 0.,
        angles: [0., 170.],
    });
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

#[test]
fn preparing_uses_what_a_frame_limit_leaves() {
    let ms = |x: f64| Duration::from_secs_f64(x / 1000.);
    // No limit: a quarter of the frame, but never a crawl or a jolt.
    assert_eq!(super::share(ms(0.7), ms(0.)), ms(1.));
    assert_eq!(super::share(ms(12.), ms(0.)), ms(3.));
    assert_eq!(super::share(ms(100.), ms(0.)), ms(8.));
    // A limit of 90 or 60 frames would sleep most of it.
    assert_eq!(super::share(ms(11.), ms(10.)), ms(7.5));
    assert_eq!(super::share(ms(16.), ms(16.)), ms(12.));
    assert_eq!(super::share(ms(100.), ms(96.)), ms(25.));
}

/// Saves all through a long run, some of them deleted, and another way on from
/// an early one: after a restart every one that is left is exact.
#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_every_save_of_a_long_run_is_exact_after_a_restart() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = crate::play::record::tests::Folder::new("long-saves");
    let begin = || {
        let mut g = game();
        g.saves.open_in("surf_anubis", &dir.0.join("saves"));
        g.record.open("surf_anubis", false);
        g.enable_history().unwrap();
        let lap = Lap::new(&mut g, 1000);
        (g, lap, Console::new("surf_anubis", false))
    };
    let now = |g: &Game| {
        (
            state(&g.player),
            g.course.as_ref().unwrap().attempt().text(),
        )
    };
    let (mut g, mut lap, mut c) = begin();
    g.restart();
    let mut made = vec![];
    for i in 0..24 {
        if i == 16 {
            act(&mut g, &mut c, "sl_load 3");
        }
        lap.go(&mut g, &mut c, 47, |_| {});
        act(&mut g, &mut c, "sl_save");
        made.push(now(&g));
    }
    // From the back: the numbers of the ones before stay.
    for i in [20, 13, 7, 2] {
        act(&mut g, &mut c, &format!("sl_del {i}"));
        made.remove(i - 1);
    }
    g.record.writer.finish();
    drop(g);
    let (mut g, _, mut c) = begin();
    assert_eq!(g.saves.list.len(), made.len());
    for (i, was) in made.iter().enumerate() {
        act(&mut g, &mut c, &format!("sl_load {}", i + 1));
        let (note, bad) = g.saves.note().unwrap();
        assert!(!bad && note.ends_with("u/s"), "{note}");
        assert_eq!(now(&g), *was, "save {}", i + 1);
    }
}
