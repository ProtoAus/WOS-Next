// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use wosnext::{
    labfeed::{Dot, Phase},
    simulation::Player,
};

fn finish() -> Batch {
    let lead = (0..10)
        .map(|i| {
            Dot::sample(
                &Player {
                    pos: [i as f32, 3., 4.],
                    vel: [65., 0., -20.],
                    yaw: 40.,
                    pitch: 5.,
                    ..Player::default()
                },
                false,
                false,
            )
        })
        .collect();
    Batch {
        phase: Phase::Verified,
        width: 12,
        round: 0,
        steps: 30,
        kept: 1,
        zero: 2,
        lead,
        paths: vec![],
        pruned: vec![],
    }
}
#[test]
fn sampled_rec_keeps_the_course_clock_and_real_post_step_poses() {
    let b = finish();
    for leg in [(0, 0), (0, 1), (0, 5), (3, 0)] {
        let data = rec::encode("surf_garden", leg, &b).unwrap();
        let text = std::str::from_utf8(&data).unwrap();
        let stage = leg.1;
        assert!(text.contains(&format!(
            "startseg {}\nleg {stage}\n",
            stage.saturating_sub(1)
        )));
        assert!(text.contains("begin\n-0.030 0 3 4 65 0 -20 5 40 0 0 0 0 0\n"));
        assert!(text.ends_with("end 7 10 2 0\n"));
        let read = rec::decode(&data, "surf_garden", leg, 7).unwrap();
        assert_eq!(read.lead.len(), 8);
        for (sample, original) in read.lead.iter().zip(&b.lead[2..]) {
            assert_eq!(sample.pos, original.pos);
            assert_eq!(sample.vel, original.vel);
        }
        assert!(rec::decode(&data, "surf_anubis", leg, 7).is_err());
        for wrong in [(0, 0), (0, 1), (0, 5), (3, 0)] {
            assert_eq!(
                rec::decode(&data, "surf_garden", wrong, 7).is_ok(),
                wrong == leg
            );
        }
        assert!(rec::decode(&data, "surf_garden", leg, 17).is_err());
        for bad in [
            text.replace(&format!("leg {stage}"), "leg 2"),
            text.replace("startseg ", "startseg 9"),
            text.replace("begin", "leg 0\nbegin"),
            text.replace(" 65 ", " NaN "),
            text.replace("0.015", "0.01"),
            text.replace("end ", "truncated "),
        ] {
            assert!(rec::decode(bad.as_bytes(), "surf_garden", leg, 7).is_err());
        }
    }
    assert!(rec::encode("surf_garden", (1, 1), &b).is_err());
    assert!(rec::encode("surf_garden", (0, 64), &b).is_err());
    assert!(
        rec::encode(
            "surf_garden",
            (0, 0),
            &Batch {
                phase: Phase::Partial,
                ..b
            }
        )
        .is_err()
    );
}
#[test]
fn only_a_wos_run_receipt_can_report_success() {
    assert!(matches!(
        verdict("shown 41\n"),
        Ok(Reply::Upload(Submission::Published, 41))
    ));
    assert!(matches!(
        verdict("held 5"),
        Ok(Reply::Upload(Submission::Pending, 5))
    ));
    for bad in [
        "unknown",
        "cancelled",
        "refused",
        "shown 0",
        "shown",
        "held -3",
        "shown 2\nshown 12",
    ] {
        assert!(verdict(bad).is_err());
    }
}
#[test]
fn rows_require_a_positive_id_and_bounded_ordered_course_times() {
    let rows = parse("8\t42\t101\tSurfer\n11\t43\t103\tOther\n").unwrap();
    assert_eq!(
        (rows[0].id, rows[0].ticks, rows[0].player.as_str()),
        (8, 42, "Surfer")
    );
    for bad in [
        "0\t42\t101\tA",
        "1\t0\t101\tA",
        "1\t42\t101\tA\n2\t1\t104\tB",
        "1\t3\t1\tA\tB",
    ] {
        assert!(parse(bad).is_err());
    }
}
#[test]
#[ignore = "public WOS TAS read only: listed run and visual samples"]
fn live_public_line_samples() {
    let map = "surf_sandtrap2";
    for leg in [(0, 0), (1, 0)] {
        let Reply::Rows(rows) = request(map, leg, Request::Board).unwrap() else {
            panic!()
        };
        let first = &rows[0];
        let batch = public_run(map, leg, first.id, first.ticks).unwrap();
        assert_eq!(batch.lead.len(), first.ticks + 1);
    }
}

#[test]
fn preview_is_read_only_and_never_borrows_another_routes_times() {
    let mut c = Console::new("surf_garden", false);
    c.lab.routes = vec![Target::Main, Target::Stage(5), Target::Bonus(3)];
    c.lab.open = true;
    assert_eq!(Board::requested(&c), Some((0, 0)));
    let mut b = Board::default();
    b.open("surf_garden");
    b.fetch(&c);
    assert!(b.job.is_none(), "offline must not start a read");
    b.allowed = true;
    b.store((0, 0), Some(parse("7\t538\t101\tA\n").unwrap()));
    assert_eq!(b.rows(c.lab.tas_leg().unwrap())[0].ticks, 538);
    c.lab.selected = 1;
    assert_eq!(Board::requested(&c), Some((0, 5)));
    assert!(b.rows(c.lab.tas_leg().unwrap()).is_empty());
    b.store((0, 5), Some(parse("8\t300\t105\tB\n").unwrap()));
    b.fetch(&c);
    assert!(b.job.is_none(), "reuse a fresh page");
    assert_eq!(b.rows(c.lab.tas_leg().unwrap())[0].ticks, 300);
    c.lab.selected = 2;
    assert_eq!(Board::requested(&c), Some((3, 0)));
    assert!(b.rows(c.lab.tas_leg().unwrap()).is_empty());
    assert!(Board::selected(&c).is_none());
    c.lab.open = false;
    assert!(Board::requested(&c).is_none());
}

#[test]
fn late_preview_reply_belongs_to_the_original_stage() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    let mut c = Console::new("surf_garden", false);
    c.lab.open = true;
    c.lab.routes = vec![Target::Bonus(5)];
    let (tx, rx) = mpsc::channel();
    g.tas.job = Some(Job {
        leg: (0, 5),
        rx,
        kind: Kind::Board,
    });
    assert!(g.tas.action().is_none());
    let before = g.tas.revision;
    assert!(
        tx.send(Ok(Reply::Rows(parse("3\t489\t100\tC\n").unwrap())))
            .is_ok()
    );
    g.poll_tas(&mut c);
    assert_ne!(before, g.tas.revision);
    assert_eq!(g.tas.rows((0, 5))[0].ticks, 489);
    assert!(g.tas.rows((0, 0)).is_empty());
    assert!(g.tas.rows(c.lab.tas_leg().unwrap()).is_empty());
    g.tas.refresh();
    assert!(g.tas.rows((0, 5)).is_empty());
}

#[test]
fn public_board_does_not_require_a_local_solver_or_expose_paths() {
    let mut board = Board::default();
    board.open("surf_other-course");
    assert_eq!(board.map.as_deref(), Some("surf_other-course"));
    for name in ["", "maps/surf_garden", "foo&track=1", "../local", "--help"] {
        board.open(name);
        assert!(board.map.is_none());
    }
}
#[test]
fn stale_uploads_and_cancellations_never_make_a_local_time() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    let mut c = Console::new("surf_garden", false);
    g.finder.show_line(Target::Main, finish());
    for reply in [verdict("cancelled"), verdict("held 4"), verdict("shown 17")] {
        let (tx, rx) = mpsc::channel();
        g.tas.job = Some(Job {
            leg: (0, 1),
            rx,
            kind: Kind::Upload,
        });
        g.tas.attached = Some(finish());
        assert!(tx.send(reply.map_err(|e| e.to_string())).is_ok());
        g.poll_tas(&mut c);
        assert!(g.finder.receipt.is_none());
        assert!(g.tas.rows((0, 0)).is_empty());
        assert!(g.tas.rows((0, 1)).is_empty());
    }
}
