// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::{
    console::Console,
    course::{Kind, display_tests::walk},
    play::{
        MOVER,
        board::File,
        history::Slot,
        record::{
            file::Run,
            tests::{Folder, Hand, game},
        },
    },
};

fn time(seconds: f64, leg: (usize, usize)) -> Time {
    Time {
        leg,
        seconds,
        kind: Kind::Clean,
        ..Time::default()
    }
}
/// One that is all there.
pub(crate) fn line(seconds: f64, leg: (usize, usize), points: Vec<Point>) -> Demoline {
    Demoline {
        which: Which::Local {
            created: seconds as u64,
            ticks: 9,
            tick: 9,
            leg,
            at: 0,
        },
        name: "Someone".into(),
        place: 1,
        time: time(seconds, leg),
        points,
        marks: vec![],
        level: 0.,
        at: None,
        looked: 0,
        flying: None,
    }
}

#[test]
fn the_fastest_is_green_and_the_slowest_red() {
    let is = |a: V, b: V| assert!(off(a, b) < 1e-6, "{a:?} {b:?}");
    let mut l = Demolines::default();
    l.lines.push(line(40., (0, 0), vec![]));
    is(l.colour(0, None), [0.3, 1., 0.35]);
    l.lines.push(line(60., (0, 0), vec![]));
    l.lines.push(line(50., (0, 0), vec![]));
    l.lines.push(line(9., (0, 2), vec![]));
    is(l.colour(0, None), [0.3, 1., 0.35]);
    is(l.colour(1, None), [1., 0.22, 0.22]);
    is(l.colour(2, None), [1., 0.9, 0.22]);
    is(l.colour(3, None), [0.3, 1., 0.35]);
    // Green is taken by the run that is being watched.
    is(l.colour(0, Some(time(45., (0, 0)))), [1., 0.9, 0.22]);
}

#[test]
fn it_goes_along_and_keeps_to_its_own_pass() {
    // Out, and the same way back a little beside it.
    let there = (0..500).map(|i| [i as f32 * 20., 0., 0.]);
    let back = (0..500).rev().map(|i| [i as f32 * 20., 40., 0.]);
    let points = there.chain(back).enumerate().map(|(i, pos)| Point {
        pos,
        tick: i as f32 * 2.,
        apart: i == 0,
    });
    let mut l = line(40., (0, 0), points.collect());
    assert!(l.window().is_none());
    l.follow([1000., 25., 0.]);
    assert_eq!(l.at, Some(50), "the first time it came by");
    for i in 0..470 {
        l.follow([1000. + i as f32 * 18., 25., 0.]);
        assert!(l.at.unwrap() < 500, "{i}: not the way back");
    }
    let [from, to] = l.window().unwrap();
    let now = l.points[l.at.unwrap()].tick;
    assert!(now - from > 66. && to - now < 267.);
    // On the way back as well, all the way to its beginning.
    for i in 0..490 {
        l.follow([9900. - i as f32 * 20., 30., 0.]);
    }
    assert!((985..=996).contains(&l.at.unwrap()), "{:?}", l.at);
    // Put somewhere else, the way begins anew.
    l.at = None;
    l.follow([200., 21., 0.]);
    assert_eq!(l.at, Some(10));
}

fn state(g: &mut Game) -> Vec<u8> {
    let mut slot = Slot::reserve(&g.player).unwrap();
    let local = Local::from_game(g);
    assert!(slot.capture(&g.player, local));
    let p = |p: &crate::play::Player| format!("{p:?}");
    let a = g.course.as_ref().unwrap().attempt();
    let course = format!("{} {:?}", a.text(), a.kinds());
    let [now, prev] = [p(&g.player), p(&g.prev)];
    let carried = crate::play::record::carried().0;
    let rest = (g.ticks, g.strafe_epoch, g.hud_revision, g.warped, g.jump_z);
    format!(
        "{now}{prev}{course}{carried:?}{rest:?}{}{:?}",
        g.course_label, g.live_turn
    )
    .into()
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_lines_appear_and_the_run_under_way_knows_nothing_of_it() {
    let _guard = MOVER.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Folder::new("demoline");
    let play = |lines: bool| -> (Vec<String>, Run) {
        let mut g = game();
        let mut c = Console::new("surf_anubis", false);
        let from = g.player.pos;
        g.course = Some(walk(from, from[0] + 50_000., "hall"));
        g.saves.open_in("surf_anubis", &dir.0.join("saves"));
        g.enable_history().unwrap();
        g.record.open("surf_anubis", false);
        g.record.map_bytes = g.saves.map_bytes;
        g.restart();
        let mut hand = Hand::new(0);
        (0..8).for_each(|_| hand.play(&mut g, &mut c, 1.5));
        let mut run = g.record.kept_now(&g.player).unwrap();
        let theirs = hand.seen.clone();
        let mut t = time(f64::from(run.ticks - 20) * 0.015, (0, 0));
        t.kind = Kind::Clean;
        run.time = Some(t);
        let ticks = run.ticks;
        g.times.sample("surf_anubis", vec![run]);
        g.restart();
        // A frame, a line, a frame: what is flown goes on in between.
        let mut seen = vec![];
        let mut frames = 0;
        for part in 0..160 {
            if lines && part == 10 {
                assert!(g.demoline(0, ticks, (0, 0), 1).unwrap());
                assert!(!g.demoline(0, ticks, (0, 0), 1).unwrap(), "away again");
                assert!(g.demoline(0, ticks, (0, 0), 1).unwrap());
            }
            hand.play(&mut g, &mut c, 0.02);
            if lines {
                let before = state(&mut g);
                assert_eq!(g.demoline_frame(g.player.pos, false), None);
                assert!(before == state(&mut g), "frame {part}");
                frames += usize::from(part >= 10 && !g.demolines.lines[0].ready());
            }
            seen.push(format!("{:?}", g.player));
        }
        if lines {
            let l = &g.demolines.lines[0];
            assert!(l.ready() && frames > 1, "in {frames} frames");
            assert_eq!(l.points.last().unwrap().tick, ticks as f32);
            // Every point is one that was flown.
            let gone = theirs.len() - ticks as usize;
            for p in l.points.iter().skip(1) {
                assert_eq!(p.pos, theirs[gone + p.tick as usize - 1].pos);
            }
            let sorts = l.marks.iter().map(|m| m.sort).collect::<Vec<_>>();
            assert!(sorts.contains(&marks::Sort::Jump), "{sorts:?}");
            assert!(l.window().is_some());
            // Through the viewer too, and that one is not disturbed either.
            g.watch(0, ticks, (0, 0)).unwrap();
            let which = l_which(&g, ticks);
            assert!(g.watch.as_ref().unwrap().shows(which));
        }
        g.close_watch();
        (seen, g.record.kept_now(&g.player).unwrap())
    };
    let (with, _) = play(true);
    let (without, _) = play(false);
    assert_eq!(with, without);
}
fn l_which(g: &Game, tick: u32) -> Which {
    let f: &File = &g.times.files[0];
    f.which(&f.find(tick, (0, 0)).unwrap(), tick)
}
