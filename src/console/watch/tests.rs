// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Hit, Layout};
use crate::{console::Console, video::Event};

fn press(c: &mut Console, kind: i32, key: &str) {
    let mut e = Event::sample(0, kind, key);
    e.key = key.bytes().map(i32::from).sum();
    c.event(&e);
}
fn button(c: &mut Console, kind: i32, which: i32, [x, y]: [f32; 2]) {
    let mut e = Event::sample(0, kind, "");
    (e.key, e.x, e.y) = (which, x, y);
    c.event(&e);
}
fn sent(c: &mut Console) -> Vec<String> {
    c.actions.drain(..).collect()
}

#[test]
fn idle_guide_controls_do_not_steal_the_first_click_or_hide_while_paused() {
    use std::time::{Duration, Instant};
    let mut c = Console::new("surf_test", false);
    c.show_tas(true, 1.);
    c.watch.can_submit = true;
    c.watch.last_input = Some(Instant::now() - Duration::from_secs(5));
    c.watch.idle(true);
    assert!(!c.watch.hidden);
    c.watch.idle(false);
    assert!(c.watch.hidden);
    let [x, y, w, h] = c.watch_layout().go;
    button(&mut c, 6, 1, [x + w / 2., y + h / 2.]);
    assert!(!c.watch.hidden && sent(&mut c).is_empty());
    c.watch.idle(false);
    assert!(!c.watch.hidden);
    press(&mut c, 2, "F6");
    assert_eq!(sent(&mut c), ["surfline menu"]);
}

#[test]
fn keys_steer_the_replay_and_never_the_game_under_it() {
    let mut c = Console::new("surf_test", false);
    c.watch.show(true);
    assert!(c.captured() && !c.windowed());
    for (key, what) in [
        ("Space", "viewer pause"),
        ("Left", "viewer skip -5"),
        ("Right", "viewer skip 5"),
        ("Home", "viewer to 0"),
        (".", "viewer tick 1"),
        ("Up", "viewer speed 2"),
        ("F", "viewer camera"),
        ("Return", "viewer go"),
        ("1", "viewer save"),
        ("2", "sl_load"),
        ("T", "rewind"),
        ("Escape", "viewer close"),
    ] {
        press(&mut c, 2, key);
        press(&mut c, 3, key);
        assert_eq!(sent(&mut c), [what], "{key}");
    }
    for key in ["R", "4", "V", "Z", "Left Ctrl"] {
        press(&mut c, 2, key);
        press(&mut c, 3, key);
        assert!(sent(&mut c).is_empty(), "{key}");
    }
    assert!(!c.saves && !c.down("+sl_hold"));
    // The wheel: a second of a run, a moment of the player's own.
    let mut wheel = Event::sample(0, 8, "");
    wheel.dy = -1.;
    c.event(&wheel);
    c.watch.own = true;
    c.event(&wheel);
    assert_eq!(sent(&mut c), ["viewer skip -1", "viewer tick -10"]);
    // The walking keys fly the camera, held until they are let go.
    press(&mut c, 2, "W");
    assert!(c.down("+forward"));
    press(&mut c, 3, "W");
    assert!(!c.down("+forward"));
    // The console opens over it and takes the keys.
    let mut e = Event::sample(0, 2, "`");
    e.key = 53;
    c.event(&e);
    press(&mut c, 2, "Space");
    assert!(c.visible && sent(&mut c).is_empty());
    press(&mut c, 2, "Escape");
    assert!(!c.visible && c.watch.open && sent(&mut c).is_empty());
    // Tab: the times over the replay, and back to it.
    press(&mut c, 2, "Tab");
    press(&mut c, 3, "Tab");
    assert!(c.board.pinned);
    press(&mut c, 2, "Escape");
    assert!(!c.board.open && c.watch.open && sent(&mut c).is_empty());
}

#[test]
fn the_timeline_follows_the_pointer_and_the_right_button_looks_around() {
    let mut c = Console::new("surf_test", false);
    c.watch.show(true);
    let l = c.watch_layout();
    let [x, y, w, h] = l.line;
    let at = |part: f32| [x + w * part, y + h * 0.5];
    button(&mut c, 5, 0, at(0.5));
    assert_eq!((c.watch.hover, c.watch.pointed), (Hit::Line, Some(0.5)));
    assert!(sent(&mut c).is_empty(), "only pointed at");
    button(&mut c, 6, 1, at(0.25));
    // Away from the bar the drag goes on, and ends at its end.
    button(&mut c, 5, 0, [x + w * 2., 0.]);
    button(&mut c, 7, 1, at(0.75));
    button(&mut c, 5, 0, at(0.1));
    assert_eq!(
        sent(&mut c),
        ["viewer to 0.25", "viewer to 1", "viewer to 0.75"]
    );
    let [a, b, ..] = l.faster;
    button(&mut c, 6, 1, [a + 3., b + 3.]);
    button(&mut c, 6, 1, [a + 3., b + 3.]);
    assert_eq!(sent(&mut c), ["viewer speed 2", "viewer speed 4"]);
    button(&mut c, 6, 3, [300., 300.]);
    assert!(!c.captured(), "the pointer is the camera's now");
    button(&mut c, 7, 3, [300., 300.]);
    assert!(c.captured());
    button(&mut c, 6, 3, [300., 300.]);
    c.event(&Event::sample(0, 9, ""));
    assert!(c.captured(), "focus lost while looking");
}

#[test]
fn the_bar_fits_every_size_beside_the_key_display() {
    let bottom = [[1398., 940., 250., 156.], [1664., 940., 192., 156.]];
    for (size, pads, free) in [
        ([1920., 1200.], bottom, true),
        // Moved to the left, moved up, and switched off.
        (
            [1920., 1200.],
            [[20., 1000., 192., 156.], [230., 1000., 250., 156.]],
            true,
        ),
        (
            [1920., 1200.],
            bottom.map(|[x, _, w, h]| [x, 300., w, h]),
            true,
        ),
        ([3840., 2160.], Default::default(), true),
        (
            [1280., 720.],
            [[1088., 564., 192., 156.], [832., 564., 250., 156.]],
            true,
        ),
        // No room beside them.
        (
            [720., 480.],
            [[528., 324., 192., 156.], [272., 324., 250., 156.]],
            false,
        ),
    ] {
        let l = Layout::new(size, &pads, true);
        let [x, y, w, h] = l.panel;
        assert!(x >= 0. && x + w <= size[0] && y + h <= size[1], "{size:?}");
        let covers = |p: &[f32; 4]| p[0] < x + w && p[0] + p[2] > x && p[1] + p[3] > y;
        assert_eq!(!pads.iter().any(covers), free, "{size:?} {:?}", l.panel);
        let parts = [
            l.close, l.play, l.slower, l.speed, l.faster, l.camera, l.line, l.go, l.save,
        ];
        for (i, a) in parts.iter().enumerate() {
            assert!(a[0] >= x && a[0] + a[2] <= x + w && a[2] > 0.);
            assert!(a[1] >= y && a[1] + a[3] <= y + h);
            for b in &parts[i + 1..] {
                let apart = a[0] + a[2] <= b[0]
                    || b[0] + b[2] <= a[0]
                    || a[1] + a[3] <= b[1]
                    || b[1] + b[3] <= a[1];
                assert!(apart, "{size:?} {a:?} {b:?}");
            }
        }
        assert!(l.line[2] > 250.);
    }
    let middle = Layout::new([1920., 1200.], &[], false).panel;
    assert_eq!(middle[0] + middle[2] * 0.5, 960.);
}
