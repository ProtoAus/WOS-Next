// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::course::display_tests::fixture;

fn press(c: &mut Console, key: &str) {
    for kind in [2, 3] {
        let mut e = Event::sample(0, kind, key);
        e.key = key.bytes().map(i32::from).sum();
        c.event(&e);
    }
}

#[test]
fn scores_and_lab_are_mutually_exclusive_and_escape_goes_back_to_play() {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    g.course = Some(fixture());
    let mut c = Console::new("surf_anubis", false);
    press(&mut c, "W");
    press(&mut c, "F6");
    g.actions(&mut c);
    assert!(c.lab.open && c.captured() && !c.board.open && !c.down("+forward"));
    let initial = c.lab.revision;
    c.lab.sync(&g);
    assert_eq!(
        c.lab.revision, initial,
        "idle menu keeps its cached drawing"
    );
    press(&mut c, "Tab");
    assert!(c.board.pinned && !c.lab.open);
    for key in ["F", "C", "P", "H"] {
        press(&mut c, key);
    }
    assert!(c.actions.is_empty());
    press(&mut c, "F6");
    g.actions(&mut c);
    assert!(c.lab.open && !c.board.open);
    press(&mut c, "Escape");
    assert!(!c.lab.open && !c.captured() && !c.picker.open);
    c.run("bind f8 surflab");
    press(&mut c, "F8");
    g.actions(&mut c);
    press(&mut c, "Home");
    press(&mut c, "Right");
    press(&mut c, "Return");
    assert_eq!(
        c.actions.pop_front().as_deref(),
        Some("lab_find main first")
    );
    assert!(!c.captured());
}

#[test]
fn memory_shortcuts_preserve_the_selected_route_and_camera() {
    for (key, verb) in [("l", "load"), ("r", "resume"), ("d", "deep")] {
        let mut c = Console::new("surf_anubis", false);
        c.lab.open = true;
        c.lab.routes = vec![Target::Main, Target::Bonus(4)];
        c.lab.selected = 1;
        c.lab.camera = Mode::Chase;
        press(&mut c, key);
        assert_eq!(
            c.actions.pop_back(),
            Some(format!("lab_find {verb} b4 chase"))
        );
    }
}
#[test]
fn preview_follows_the_settled_selection_not_the_active_guide() {
    let mut c = Console::new("surf_garden", false);
    c.lab.routes = vec![Target::Main, Target::Stage(5), Target::Bonus(2)];
    c.lab.status.target = Some(Target::Main);
    assert_eq!(c.lab.tas_leg(), None);
    c.lab.open = true;
    assert_eq!(c.lab.tas_leg(), Some((0, 0)));
    for (key, leg) in [("Down", (0, 5)), ("End", (2, 0)), ("Home", (0, 0))] {
        press(&mut c, key);
        assert!(
            c.lab.tas_after.is_some(),
            "scrolling must not start a read immediately"
        );
        c.lab.tas_after = Some(Instant::now() + Duration::from_secs(5));
        assert_eq!(c.lab.tas_leg(), None);
        c.lab.tas_after = Some(Instant::now());
        assert_eq!(c.lab.tas_leg(), Some(leg));
    }
    press(&mut c, "F5");
    assert_eq!(c.actions.pop_front().as_deref(), Some("refresh_tas"));
    assert!(c.actions.is_empty() && c.lab.open && !c.board.open);
    press(&mut c, "Escape");
    assert_eq!(c.lab.tas_leg(), None);
}

#[test]
fn long_lists_keep_selection_visible_and_controls_agree_with_hit_testing() {
    let mut l = Lab {
        routes: (1..=97).map(Target::Stage).collect(),
        ..Lab::default()
    };
    for panel in [
        [0., 0., 600., 360.],
        [30., 70., 615., 438.],
        window::DEFAULT,
        [0., 0., 1280., 720.],
    ] {
        let layout = Layout::new(panel);
        for i in [0, 44, 96] {
            l.select(i, panel);
            assert!((l.first..l.first + layout.rows).contains(&i));
            let [x, y, w, h] = layout.slot(i - l.first);
            assert_eq!(layout.hit(&l, x + w / 2., y + h / 2.), Hit::Route(i));
            for result in [None, Some((Phase::Verified, 81))] {
                l.status.target = result.map(|_| l.routes[i]);
                l.status.result = result;
                l.status.submission = Submission::Ready;
                let ([_, top, _, height], caption) = layout.standings(&l);
                assert!(height >= 46., "room for at least one time");
                if panel == window::DEFAULT {
                    assert!(
                        height >= 90. && caption,
                        "default fits top three plus camera help"
                    );
                }
                layout.controls(&l, |[x, y, w, h], hit, _| {
                    match hit {
                        Hit::Camera(_) => {
                            assert!(top + height <= y - if caption { 68. } else { 0. })
                        }
                        Hit::Prev | Hit::Next => (),
                        _ => assert!(y + h <= top),
                    }
                    assert!(
                        x >= panel[0]
                            && y >= panel[1]
                            && x + w <= panel[0] + panel[2] + 0.01
                            && y + h <= panel[1] + panel[3]
                    );
                    assert_eq!(layout.hit(&l, x + w / 2., y + h / 2.), hit);
                });
            }
        }
    }
}
