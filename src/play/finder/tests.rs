// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::{course::display_tests::fixture, video::View};
use wosnext::{
    labfeed::{CUT, Dot},
    simulation::Player,
};

fn line() -> Batch {
    let p = Player {
        pos: [10., 20., 30.],
        vel: [500., 0., -90.],
        yaw: 359.,
        pitch: 30.,
        eye: 64.,
        ..Player::default()
    };
    let q = Player {
        pos: [12., 22., 32.],
        yaw: 1.,
        pitch: 40.,
        eye: 46.,
        ducked: 1,
        ..p
    };
    Batch {
        phase: Phase::Verified,
        width: 24,
        round: 3,
        steps: 81,
        kept: 1,
        zero: 0,
        lead: vec![Dot::sample(&p, false, true), Dot::sample(&q, false, false)],
        paths: vec![],
        pruned: vec![],
    }
}
#[test]
fn first_person_uses_exact_eyes_and_shortest_yaw_not_direction_of_travel() {
    let mut f = Finder::default();
    f.show_line(Target::Main, line());
    f.control("camera first").unwrap();
    f.cursor = 0.5;
    let v = f.camera_at(None).unwrap();
    assert_eq!(v.eye, [11., 21., 86.]);
    assert_eq!((v.yaw, v.pitch), (360., 35.));
    assert!(f.rider([400.; 3]).is_none());
    f.control("camera chase").unwrap();
    assert!(f.rider([400.; 3]).is_some());
    assert!(f.rider(v.eye).is_none());
    f.control("camera start").unwrap();
    let a = f.camera_at(None).unwrap();
    f.cursor = 1.;
    assert_eq!(a.eye, f.camera_at(None).unwrap().eye);
}
#[test]
fn never_blend_across_a_gate_or_follow_a_finish_into_the_next_spawn() {
    let mut f = Finder::default();
    let mut b = line();
    b.lead[1].flags |= CUT;
    b.lead[1].pos = [9999.; 3];
    f.show_line(Target::Stage(1), b);
    let original = f.sample().unwrap();
    f.cursor = 0.9;
    assert_eq!(f.sample().unwrap(), original);
    f.cursor = 1.;
    assert_eq!(f.sample().unwrap(), original);
    f.frame.as_mut().unwrap().lead.push(original);
    assert_eq!(f.sample().unwrap().pos, [9999.; 3]);
    f.frame.as_mut().unwrap().phase = Phase::Search;
    assert!(f.rider([0.; 3]).is_none());
}
#[test]
fn menu_and_camera_commands_leave_player_untouched() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    g.course = Some(fixture());
    let mut c = Console::new("surf_anubis", false);
    c.run("surfline menu");
    g.actions(&mut c);
    assert!(c.board.open);
    c.board_done();
    let old = g.player;
    g.finder.show_line(Target::Stage(1), line());
    for (mode, key) in [
        (Mode::First, "first"),
        (Mode::Chase, "chase"),
        (Mode::Start, "start"),
        (Mode::Free, "free"),
    ] {
        c.run(&format!("surfline camera {key}"));
        g.actions(&mut c);
        g.finder_frame(&mut c, 0.01);
        assert!(g.finder.observing());
        assert_eq!(g.finder.camera, mode);
        let mut view = View::default();
        g.finder.apply(&mut view);
        assert_ne!(view.eye, [0.; 3]);
        c.dx = 10.;
        g.look(&mut c);
        assert_eq!(g.player, old);
    }
    c.run("surfline pause");
    g.actions(&mut c);
    let t = g.finder.cursor;
    g.finder_frame(&mut c, 0.05);
    assert_eq!(g.finder.cursor, t);
    c.run("surfline off");
    g.actions(&mut c);
    assert!(!g.finder.active());
    assert_eq!(g.player, old);
}
#[test]
fn name_and_worker_selection_agree() {
    for (arg, target) in [
        ("main", Target::Main),
        ("stage 1", Target::Stage(1)),
        ("2", Target::Stage(2)),
        ("bonus 2", Target::Bonus(2)),
        ("b1", Target::Bonus(1)),
    ] {
        assert_eq!(Target::parse(arg, true, (0, 3)).unwrap(), target);
        assert_eq!(
            Target::parse(&target.token(), true, (0, 3)).unwrap(),
            target
        );
    }
    assert_eq!(Target::parse("", true, (3, 1)).unwrap(), Target::Bonus(3));
    for arg in ["0", "stage 0", "b0", "bonus", "1 2", "bonus -2"] {
        assert!(Target::parse(arg, true, (0, 2)).is_err());
    }
}
