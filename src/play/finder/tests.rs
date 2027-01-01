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
    assert!(c.lab.open && !c.board.open);
    c.finder_menu(&g);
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
fn prompts_are_optional_and_best_times_are_per_stage_per_map() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    let mut c = Console::new("no_local_search_worker", false);
    g.tas.open("surf_garden");
    g.tas.allowed = true;
    g.finder.show_line(Target::Main, line());
    g.finder.fresh_finish = true;
    assert!(!c.on("tas_prompt"));
    g.offer_tas(&mut c);
    assert!(!c.board.open);
    c.run("tas_prompt 1");
    assert!(c.on("tas_prompt"));
    g.offer_tas(&mut c);
    assert!(!c.board.open, "equal time does not prompt");
    // No local map: observe the prompt action, without any network job.
    g.finder.target = Some(Target::Stage(1));
    g.offer_tas(&mut c);
    assert!(c.board.open);
    c.board.open = false;
    g.tas.open("surf_anubis");
    g.offer_tas(&mut c);
    assert!(!c.board.open, "offline on this map");
    g.tas.open("surf_garden");
    g.tas.allowed = true;
    g.offer_tas(&mut c);
    assert!(c.board.open, "a new map session has no best yet");
    c.board.open = false;
    g.finder.show_line(Target::Stage(2), line());
    g.offer_tas(&mut c);
    assert!(!c.board.open, "watching is not searching");
}

#[test]
fn only_live_finishes_can_open_a_public_tas_upload() {
    use crate::{course::Kind, play::tas::Submission, video::Event};
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    g.course = Some(fixture());
    let mut c = Console::new("surf_anubis", false);
    g.open_runs("surf_anubis", false, &mut c);
    g.finder.show_line(Target::Stage(2), line());
    assert_eq!(g.submission(), Submission::Unavailable);
    g.finder.fresh_finish = true;
    assert!(g.finder.can_submit());
    g.finder.target = Some(Target::Bonus(1));
    assert!(g.finder.can_submit());
    assert_eq!(g.submission(), Submission::Unavailable); // network off
    assert!(g.submit_tas(&mut c).is_err());
    g.tas.allowed = true;
    assert_eq!(g.submission(), Submission::Ready);
    g.finder.local_guide = true;
    assert!(!g.finder.can_submit());
    assert_eq!(g.submission(), Submission::Unavailable);
    g.finder.local_guide = false;
    g.finder.target = Some(Target::Stage(2));
    g.finder_frame(&mut c, 0.);
    assert!(c.watch.tas && c.watch.open && !g.watching());
    assert_eq!(g.submission(), Submission::Ready);
    let player = g.player;
    let click = |c: &mut Console, [x, y, w, h]: [f32; 4]| {
        for kind in [6, 7] {
            let mut e = Event::sample(0, kind, "");
            (e.key, e.x, e.y) = (1, x + w / 2., y + h / 2.);
            c.event(&e);
        }
    };
    let bar = c.watch_layout();
    click(&mut c, bar.line);
    click(&mut c, bar.faster);
    g.actions(&mut c);
    assert!(g.finder.paused);
    assert!((g.finder.cursor - 0.5).abs() < 0.01);
    assert_eq!(g.finder.speed(), 2.);
    click(&mut c, bar.go);
    assert_eq!(c.actions.pop_front().as_deref(), Some("surfline submit"));
    g.finder.show_line(Target::Main, line());
    g.finder.public_replay = true;
    assert_eq!(g.submission(), Submission::Unavailable);
    assert!(g.submit_tas(&mut c).is_err());
    assert!(g.times.rows((0, 2), Kind::Clean).is_empty());
    assert!(g.times.rows((0, 2), Kind::Segmented).is_empty());
    assert!(c.board.lines.is_empty());
    assert_eq!(g.player, player);
    g.finder.transport("close");
    g.finder_frame(&mut c, 0.1);
    assert!(!c.watch.open && !c.watch.tas);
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
