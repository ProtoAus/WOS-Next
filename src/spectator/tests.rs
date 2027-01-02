// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::{input::Input, video::Event};
use std::time::Duration;

fn ghost(id: u32, yaw: f32) -> Ghost {
    Ghost {
        id,
        segment: 1,
        gear: 0,
        pose: surf_rooms::Pose {
            feet: [id as f32 * 100., 0., 4.],
            pitch: 3.,
            yaw,
            ..Default::default()
        },
        alpha: 1.,
        paint: [0; 2],
        velocity: [0.; 3],
        phase: 0.,
    }
}
fn preview() -> (Console, Game, Director, View) {
    let mut c = Console::new("test", false);
    c.set_spectating(true);
    let g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    (c, g, Director::default(), View::default())
}
fn mouse(button: i32) -> Event {
    let mut e = Event::sample(1, 6, "");
    e.key = button;
    e
}
const STEP: Duration = Duration::from_millis(16);

#[test]
fn first_person_is_the_sample_and_switches_follow_members_not_slots() {
    let (mut c, g, mut d, mut view) = preview();
    c.run("bind mouse1 quit;bind mouse2 restart");
    let at = Instant::now();
    let mut subjects = [
        ("A", ghost(1, 359.)),
        ("B", ghost(2, 42.)),
        ("C", ghost(3, 90.)),
    ];
    d.update(&mut c, &g, &mut view, &subjects, at);
    assert_eq!(d.hidden(), Some(1));
    subjects.swap(0, 1);
    subjects[1].1.pose.feet[0] = 167.;
    subjects[1].1.pose.yaw = 1.;
    d.update(&mut c, &g, &mut view, &subjects, at + STEP);
    assert_eq!((view.eye, view.yaw, view.pitch), ([167., 0., 68.], 1., 3.));
    c.event(&mouse(1));
    d.update(&mut c, &g, &mut view, &subjects, at + STEP * 2);
    assert!(d.label().starts_with("C · First person"));
    assert_eq!(d.hidden(), Some(3));
    c.event(&mouse(3));
    d.update(&mut c, &g, &mut view, &subjects, at + STEP * 3);
    assert_eq!(d.hidden(), Some(1));
    assert!(c.actions.is_empty());
    d.update(&mut c, &g, &mut view, &subjects[..1], at + STEP * 4);
    assert_eq!(d.hidden(), Some(2));
    d.update(&mut c, &g, &mut view, &[], at + STEP * 5);
    assert_eq!(d.hidden(), None);
    assert!(d.label().starts_with("Waiting"));
}

#[test]
fn bound_jump_cycles_once_and_chase_eases_only_within_a_segment() {
    let (mut c, g, mut d, mut view) = preview();
    let at = Instant::now();
    let mut subject = [("A", ghost(1, 359.))];
    d.update(&mut c, &g, &mut view, &subject, at);
    c.run("bind j +jump");
    let mut e = Event::sample(1, 2, "J");
    c.event(&e);
    e.clicks = 1;
    c.event(&e);
    subject[0].1.pose.yaw = 1.;
    d.update(&mut c, &g, &mut view, &subject, at + STEP);
    assert!(d.label().contains("Third person"));
    assert_eq!(d.hidden(), None);
    assert!((359. ..360.).contains(&view.yaw));
    assert!((0. ..128.).contains(&d.reach));
    subject[0].1.segment += 1;
    subject[0].1.pose.feet = [4000., 0., 0.];
    subject[0].1.pose.yaw = 180.;
    d.update(&mut c, &g, &mut view, &subject, at + STEP * 2);
    assert!(view.eye[0] > 4120. && view.yaw.abs() == 180.);
    let mut wheel = Event::sample(1, 8, "");
    wheel.dy = 1.;
    c.event(&wheel);
    d.update(&mut c, &g, &mut view, &subject, at + STEP * 3);
    assert!(d.label().contains("Freecam"));
    c.event(&wheel);
    d.update(&mut c, &g, &mut view, &subject, at + STEP * 4);
    assert_eq!(d.hidden(), Some(1));
    assert!(!c.wheel && !c.down("+jump"));
}

#[test]
fn results_orbit_keeps_the_rider_centred_without_touching_render_settings() {
    let (_, g, _, mut view) = preview();
    view.fov = 93.;
    for t in [0., 5., 10., 15.] {
        orbit(&g, &mut view, [20., 10., 2.], t);
        let (s, c) = view.yaw.to_radians().sin_cos();
        let (p, cp) = view.pitch.to_radians().sin_cos();
        let to_pivot = add([20., 10., 40.], scale(view.eye, -1.));
        assert!((dot(to_pivot, [c * cp, s * cp, -p]) - 180.).abs() < 0.001);
        assert_eq!(view.fov, 93.);
    }
}

#[test]
fn free_flight_never_steers_the_player_or_consumes_chat_and_menu_clicks() {
    let (mut c, mut g, mut d, mut view) = preview();
    let before = g.player;
    let at = Instant::now();
    let subjects = [("A", ghost(1, 0.)), ("B", ghost(2, 42.))];
    d.update(&mut c, &g, &mut view, &subjects, at);
    let key = |name| Event::sample(1, 2, name);
    c.run("sensitivity 1;m_yaw 1;m_pitch 1;bind x setang 12 34 0");
    let mut look = Event::sample(1, 5, "");
    look.dx = 30.;
    look.dy = 4.;
    let mut q = Input::new(0);
    let mut events = [
        key("Space"),
        Event::sample(1, 3, "Space"),
        key("Space"),
        key("W"),
        key("X"),
        look,
    ]
    .into_iter();
    q.poll(|| events.next());
    let frame = q.frame(16_000_000, &mut c, &mut g, false, |_, _| true);
    assert_eq!(frame.mouse, [0.; 2]);
    d.update(&mut c, &g, &mut view, &subjects, at + STEP);
    assert_eq!((view.yaw, view.pitch), (-30., 7.));
    assert!(view.eye[0] > 100.);
    assert_eq!(g.player, before);
    c.can_chat = true;
    c.event(&key("Y"));
    c.event(&key("Space"));
    c.event(&mouse(3));
    assert!(c.room_draft.is_some());
    let eye = view.eye;
    d.update(&mut c, &g, &mut view, &subjects, at + STEP * 2);
    assert_eq!(view.eye, eye);
    c.event(&key("Escape"));
    c.toggle();
    c.event(&mouse(1));
    d.update(&mut c, &g, &mut view, &subjects, at + STEP * 3);
    assert!(d.label().starts_with("A · Freecam"));
    c.toggle();
    c.event(&key("W"));
    assert!(c.down("+forward"));
    c.set_spectating(false);
    assert!(!c.down("+forward"));
    c.set_spectating(true);
    d.update(&mut c, &g, &mut view, &subjects, at + STEP * 4);
    assert_eq!(d.hidden(), Some(1));
}
