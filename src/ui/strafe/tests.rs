// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

#[test]
fn turn_window_integrates_path_across_wrap_and_gates_direction() {
    let mut s = State::default();
    for i in 0..=400 {
        let t = i as f64 / 2000.;
        s.sample(t, (359. + (t * 180.) as f32) % 360., 0.2);
    }
    assert!(s.left && (s.rate - 180.).abs() < 0.01);
    assert!(s.history.len() <= SAMPLES);
    // A wobble is travel, not a reversal of the last coherent turn.
    s.sample(0.21, 5., 0.2);
    assert!(s.left && s.rate > 300.);
    s.sample(0.22, 335., 0.2);
    s.sample(0.40, 315., 0.2);
    assert!(!s.left);
}

#[test]
fn plane_target_is_not_flat_air_and_lost_wish_has_no_grade() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    let mut c = Console::new("", false);
    c.run("hud_strafe_strict 1; hud_strafe_best 1; hud_strafe_why 1");
    g.player.vel = [1000., 0., 0.];
    g.cmd.airaccelerate = 150.;
    g.cmd.dt = 0.015;
    g.cmd.gravity = 800.;
    g.cmd.maxspeed = 250.;
    g.cmd.side = 450.;
    let mut s = State::default();
    let settings = Settings::read(&c);
    let (air, _, _) = s.target(&c, &g, settings, true);
    assert!((air - 114.56).abs() < 0.1);
    s.contact = Some(0.);
    s.plane = Some((0., [0., 0.8, 0.6]));
    let (down, _, _) = s.target(&c, &g, settings, true);
    g.cmd.side = -450.;
    let (up, _, _) = s.target(&c, &g, settings, true);
    assert!((down - 19.25).abs() < 0.1 && (up - 63.25).abs() < 0.1);
    g.cmd.side = 0.;
    let (none, _, why) = s.target(&c, &g, settings, true);
    assert!(none == 0. && why != Why::None);
    s.current.time = 0.26;
    assert_eq!(s.target(&c, &g, settings, true).0, air);
    g.player.grounded = 1;
    g.player.vel = [120., 0., 0.];
    s.target(&c, &g, settings, true);
    s.current.time += 0.25;
    let (straight, _, why) = s.target(&c, &g, settings, true);
    assert!(s.regime == Regime::Ground && straight == 0. && why == Why::None);
}
