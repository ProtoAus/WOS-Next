// SPDX-License-Identifier: GPL-2.0-or-later
//! Stage, gate, and geometry checks using synthetic maps only. No clock,
//! render frames, game content or native movement initialization required.
#[cfg(test)]
use super::display::Zone;
use super::{
    Attempt, Course, Player,
    region::Region,
    zones::{Checkpoint, Start, Track},
};

fn box_at(x: f32) -> Region {
    Region::new(
        vec![
            [x - 20., -32.],
            [x + 20., -32.],
            [x + 20., 32.],
            [x - 20., 32.],
        ],
        -10.,
        120.,
    )
    .unwrap()
}
fn start(x: f32) -> Start {
    Start {
        regions: vec![box_at(x)],
        target: format!("p{x}"),
        position: None,
    }
}
pub fn fixture() -> Course {
    Course {
        run: Attempt::default(),
        cap: 3500.,
        tracks: vec![
            Track {
                starts: vec![start(0.), start(200.), start(400.)],
                checkpoints: vec![],
                ends: vec![box_at(600.)],
            },
            Track {
                starts: vec![start(1000.)],
                checkpoints: vec![
                    Checkpoint(vec![box_at(1200.), box_at(1300.)]),
                    Checkpoint(vec![box_at(1400.)]),
                ],
                ends: vec![box_at(1600.)],
            },
        ],
    }
}
#[test]
fn incompatible_snapshots_leave_course_unchanged() {
    let mut c = fixture();
    let before = c.attempt().text();
    let bad = format!("handover 0 {} 1 0 0 0 held 0 - -", usize::MAX);
    assert!(Attempt::parse(&bad).is_none());
    for bad in [
        "running 9 0 0 0 0 0 held 0 - -",
        "running 0 0 0 0 0 9 held 0 - -",
        "handover 0 2 1 0 0 0 held 0 - -",
    ] {
        assert!(!c.restore(Attempt::parse(bad).unwrap()));
        assert_eq!(c.attempt().text(), before);
    }
    assert_eq!(c.current_target(), "p0");
}

fn at(x: f32) -> Player {
    Player {
        pos: [x, 0., 0.],
        ..Player::default()
    }
}
pub fn step(c: &mut Course, a: f32, b: f32) {
    c.tick(&at(a), &at(b), 0.015);
}

#[test]
fn first_jump_tracks_launch_not_every_landing_or_checkpoint() {
    let mut c = fixture();
    assert!(!c.first_jump(at(-100.).pos)); // hallway
    assert!(c.first_jump(at(0.).pos));
    step(&mut c, 0., 100.);
    assert!(!c.first_jump(at(100.).pos));
    step(&mut c, 100., 200.);
    assert!(c.first_jump(at(200.).pos));
    step(&mut c, 200., 200.);
    step(&mut c, 200., 300.);
    assert!(!c.first_jump(at(300.).pos));
    step(&mut c, 300., 200.); // back into stage two on a full run
    assert!(c.first_jump(at(200.).pos));
    c.restart();
    assert!(c.first_jump(at(200.).pos));
    assert!(!c.first_jump(at(200.).pos));
    c.reset();
    step(&mut c, 1000., 1100.);
    let saved = c.attempt();
    assert!(c.first_jump(at(1100.).pos));
    step(&mut c, 1100., 1200.);
    assert!(!c.first_jump(at(1200.).pos));
    c.restore(saved);
    assert!(c.first_jump(at(1100.).pos));
}

#[test]
fn accepted_takeoff_that_crosses_stage_two_belongs_to_stage_one() {
    for warp in [false, true] {
        let mut c = fixture();
        step(&mut c, 0., 100.); // leave main without jumping
        assert!(c.first_jump(at(100.).pos));
        let mut after = at(300.);
        if warp {
            after.teleports = 1;
        }
        c.tick(&at(100.), &after, 0.015);
        // Real sweep crosses the S2 box, a teleport skips it entirely.
        assert_eq!(c.first_jump(after.pos), !warp);
        assert!(!c.first_jump(after.pos));
    }
}

#[test]
fn stage_handover_consumes_a_jump_inside_the_next_box_only_once() {
    let mut c = fixture();
    assert!(c.arm(0, 2));
    assert!(c.first_jump(at(200.).pos));
    step(&mut c, 200., 300.);
    step(&mut c, 300., 400.);
    assert!(c.first_jump(at(400.).pos));
    step(&mut c, 400., 500.);
    assert!(!c.first_jump(at(500.).pos));
}

#[test]
fn split_duration_excludes_holding_and_fades_on_whole_ticks() {
    let mut c = fixture();
    assert_eq!(c.display(4.).status, "IDLE");
    step(&mut c, 0., 0.);
    let armed = c.display(4.);
    assert_eq!(
        (armed.status, armed.stage, armed.stages, armed.elapsed_ms),
        ("ARMED", 1, 3, 0)
    );
    step(&mut c, 0., 100.); // departure at t=0
    step(&mut c, 100., 120.);
    let first = c.display(4.);
    assert_eq!(
        (first.status, first.elapsed_ms, first.stage_ms),
        ("RUNNING", 15, Some(15))
    );
    step(&mut c, 120., 200.); // t=30, split at stage 2
    let s = c.display(4.);
    assert_eq!(
        (s.stage, s.split_ms, s.previous_ms, s.stage_ms),
        (2, Some(30), Some(30), Some(0))
    );
    for _ in 0..5 {
        step(&mut c, 200., 200.);
    }
    assert_eq!(c.display(4.).stage_ms, Some(0));
    step(&mut c, 200., 300.); // t=120, leave stage 2
    assert_eq!(c.display(4.).stage_ms, Some(0));
    step(&mut c, 300., 300.);
    step(&mut c, 300., 400.); // t=150, only 30 ms on stage 2
    let s = c.display(4.);
    assert_eq!(
        (s.stage, s.split_ms, s.previous_ms),
        (3, Some(150), Some(30))
    );
    assert_eq!(c.display(0.).split_ms, None);
    assert_eq!(s, c.display(4.)); // a display query cannot mutate a run
    step(&mut c, 400., 500.);
    assert_eq!(c.display(0.030).split_ms, Some(150));
    step(&mut c, 500., 500.);
    assert_eq!(
        (c.display(0.030).split_ms, c.display(0.030).previous_ms),
        (None, None)
    );
    step(&mut c, 500., 600.);
    let done = c.display(4.);
    assert_eq!(
        (done.status, done.elapsed_ms, done.stage_ms),
        ("FINISHED", 195, Some(30))
    );
    step(&mut c, 600., 650.);
    assert_eq!(c.display(4.), done);
    c.reset();
    assert_eq!(c.display(4.).split_ms, None);
}

#[test]
fn standalone_stage_holds_the_finish_until_departure() {
    let mut c = fixture();
    step(&mut c, 200., 300.);
    step(&mut c, 300., 400.);
    let finish = c.display(4.);
    assert!(finish.single);
    assert_eq!(
        (
            finish.status,
            finish.stage,
            finish.elapsed_ms,
            finish.stage_ms
        ),
        ("FINISHED", 2, 15, None)
    );
    step(&mut c, 400., 400.);
    assert_eq!(finish, c.display(4.));
    step(&mut c, 400., 500.);
    let next = c.display(4.);
    assert_eq!(
        (next.status, next.stage, next.elapsed_ms),
        ("RUNNING", 3, 0)
    );
    assert!(next.single);
}

#[test]
fn teleport_skips_gates_and_alternate_volumes_count_once() {
    let mut c = fixture();
    step(&mut c, 1000., 1100.);
    let mut destination = at(1600.);
    destination.teleports = 1;
    c.tick(&at(1100.), &destination, 0.015);
    let skipped = c.display(4.);
    assert_eq!(
        (
            skipped.track,
            skipped.gates,
            skipped.gates_total,
            skipped.status
        ),
        (1, 0, 2, "RUNNING")
    );
    assert_eq!(skipped.stage_ms, None);
    step(&mut c, 1600., 1300.); // backwards: CP2 before alternate CP1
    assert_eq!(c.display(4.).gates, 1);
    let saved = c.attempt();
    step(&mut c, 1300., 1200.); // other CP1 volume
    assert_eq!(c.display(4.).gates, 1);
    step(&mut c, 1200., 1600.);
    let finished = c.display(4.);
    assert_eq!((finished.gates, finished.status), (2, "FINISHED"));
    c.restore(saved);
    assert_eq!((c.display(4.).gates, c.display(4.).status), (1, "RUNNING"));
    let mut counts = [[0usize; 4]; 2];
    c.outlines(|kind, bonus, points, bounds| {
        assert_eq!(bounds, [-10., 110.]);
        assert_eq!(points.len(), 4);
        counts[usize::from(bonus)][match kind {
            Zone::Start => 0,
            Zone::Stage => 1,
            Zone::Checkpoint => 2,
            Zone::End => 3,
        }] += 1;
    });
    assert_eq!(counts, [[1, 2, 0, 1], [1, 0, 3, 1]]);
}

/// A course of one straight walk: from around one place to another, with a
/// second stage in between. For tests that need a real finish on a real map.
/// The stage starts at a destination with a "2" behind the name.
pub fn walk(from: [f32; 3], to: f32, target: &str) -> Course {
    let around = |x: f32| {
        let (y, z) = (from[1], from[2]);
        Region::new(
            vec![
                [x - 40., y - 900.],
                [x + 40., y - 900.],
                [x + 40., y + 900.],
                [x - 40., y + 900.],
            ],
            z - 400.,
            800.,
        )
        .unwrap()
    };
    let begin = |x: f32, name: String| Start {
        regions: vec![around(x)],
        target: name,
        position: None,
    };
    Course {
        run: Attempt::default(),
        cap: 3500.,
        tracks: vec![Track {
            starts: vec![
                begin(from[0], target.into()),
                begin((from[0] + to) * 0.5, format!("{target}2")),
            ],
            checkpoints: vec![],
            ends: vec![around(to)],
        }],
    }
}
