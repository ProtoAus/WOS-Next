// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::{course::display_tests::fixture, play::record::tests::Folder};

fn session(folder: &Folder) -> Session {
    let mut r = Recorder::default();
    r.open_map("synthetic", false, true);
    r.dir = Some(folder.0.clone());
    let mut course = fixture();
    course.restart();
    r.restart_local(&course, 0);
    r.enable_local(Build {
        map: "synthetic".into(),
        bsp: [5; 32],
        zone: [7; 32],
        pads: false,
    });
    let mut session = r.evidence.unwrap();
    session.dir = folder.0.clone();
    session
}

fn input() -> Input {
    Input::capture([12., -30.], &Cmd::native_defaults()).unwrap()
}

#[test]
fn durable_pb_only_per_build_route_and_class_keeps_one_fallback() {
    let folder = Folder::new("local-pb");
    let session = session(&folder);
    let mut prefix = session.active.unwrap();
    for _ in 0..12 {
        prefix.push(input(), &session.budget);
    }
    let candidate = |elapsed| Candidate {
        dir: folder.0.clone(),
        build: session.build.clone(),
        prefix: prefix.clone(),
        route: (0, 0),
        elapsed,
        parts: 1,
    };
    let observed = || {
        let mut ticks = vec![];
        for entry in fs::read_dir(&folder.0).unwrap() {
            let path = entry.unwrap().path();
            assert_ne!(path.extension().and_then(|s| s.to_str()), Some("tmp"));
            if path.extension().is_some_and(|e| e == "wosl") {
                let bytes = fs::read(path).unwrap();
                let tape = local_tape::decode(&bytes, LONGEST_TICKS).unwrap();
                assert_eq!(tape.inputs, [input(); 12]);
                ticks.push(tape.elapsed);
            }
        }
        ticks.sort_unstable();
        ticks
    };
    for ticks in [9, 8, 7] {
        assert!(candidate(ticks).keep().unwrap());
    }
    assert!(!candidate(7).keep().unwrap());
    assert!(!candidate(10).keep().unwrap());
    assert_eq!(observed(), [7, 8]);
    file::disk::ENDS.lock().unwrap().push((folder.0.clone(), 0));
    assert!(candidate(6).keep().is_err());
    file::disk::ENDS
        .lock()
        .unwrap()
        .retain(|(dir, _)| dir != &folder.0);
    assert_eq!(observed(), [7, 8]);
    assert!(candidate(6).keep().unwrap());
    let mut other = candidate(10);
    other.build.zone[0] += 1;
    assert!(other.keep().unwrap());
    assert!(
        Candidate {
            route: (0, 2),
            ..candidate(10)
        }
        .keep()
        .unwrap()
    );
    assert!(
        Candidate {
            parts: 2,
            ..candidate(10)
        }
        .keep()
        .unwrap()
    );
    assert!(
        !Candidate {
            parts: 3,
            ..candidate(10)
        }
        .keep()
        .unwrap()
    );
    assert_eq!(observed(), [6, 7, 10, 10, 10]);
}

#[test]
fn saved_prefix_shares_complete_pages_and_clones_only_the_mutable_tail() {
    let budget = Arc::new(());
    let mut p = Prefix::new((0, (0, 0)));
    for _ in 0..PAGE + 1 {
        p.push(input(), &budget);
    }
    let saved = p.clone();
    assert_eq!(Arc::strong_count(&budget), 3);
    p.retry = true;
    p.push(input(), &budget);
    assert_eq!(Arc::strong_count(&budget), 4);
    assert!(Arc::ptr_eq(&saved.pages[0], &p.pages[0]));
    assert_eq!(saved.pages[1].inputs, [input()]);
    assert_eq!(p.pages[1].inputs, [input(), input().after_restart()]);
}

#[test]
fn missing_tick_noclip_custom_rules_practice_or_overflow_break_continuity() {
    let dir = Folder::new("local-rules");
    let mut course = fixture();
    course.restart();
    let player = Player::default();
    let c = Console::new("synthetic", false);
    let normal = Cmd::native_defaults();
    let mut s = session(&dir);
    for (revision, cmd) in [
        (
            0,
            Cmd {
                noclip: 1,
                ..normal
            },
        ),
        (
            0,
            Cmd {
                gravity: 10.,
                ..normal
            },
        ),
        (1, normal),
        (LONGEST_TICKS as u64, normal),
    ] {
        let mut p = Prefix::new((0, (0, 0)));
        if revision == LONGEST_TICKS as u64 {
            p.len = LONGEST_TICKS;
            p.revision = revision;
        }
        s.active = Some(p);
        s.tick(revision, &course, &player, &cmd, &c);
        s.tick(revision + 1, &course, &player, &normal, &c);
        assert!(s.active.is_none());
    }
    s.active = Some(Prefix::new((0, (0, 0))));
    assert!(course.restore(course.attempt().of([Kind::Practice; 2])));
    s.tick(0, &course, &player, &normal, &c);
    assert!(s.active.is_none());
}

#[test]
fn signed_elapsed_cannot_round_into_a_pb() {
    let dir = Folder::new("local-elapsed");
    let mut s = session(&dir);
    for _ in 0..5 {
        s.active.as_mut().unwrap().push(input(), &s.budget);
    }
    let mut writer = writer::Writer::default();
    let dt = f64::from(Cmd::native_defaults().dt);
    for ticks in [-1., 0., f64::NAN, 1.1, 5., f64::INFINITY] {
        s.submit(
            Time {
                leg: (0, 0),
                kind: Kind::Clean,
                seconds: ticks * dt,
                segments: 1,
                at: 0,
            },
            &mut writer,
        );
    }
    writer.finish();
    assert!(writer.done().is_none());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
}
