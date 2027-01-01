// SPDX-License-Identifier: GPL-2.0-or-later
//! Test through the ordinary console event path. Never read or write a cfg.
use super::*;

fn tap(c: &mut Console, name: &str) {
    c.event(&Event::sample(0, 2, name));
    c.event(&Event::sample(0, 3, name));
}

fn start(c: &mut Console) {
    c.run("keybinds");
    assert!(c.bindings.open && c.captured());
}

fn apply(c: &mut Console) {
    let mut e = Event::sample(0, 2, "Return");
    e.ctrl = 1;
    c.event(&e);
    assert!(!c.bindings.open);
    assert!(!c.captured());
}

#[test]
fn draft_changes_only_on_apply_and_preserves_unlisted_commands() {
    let mut c = Console::new("surf_live", false);
    c.run("bind x echo preserved");
    let original = c.binds.clone();
    assert_eq!(original["x"], "echo preserved");
    tap(&mut c, "W");
    c.event(&Event::sample(0, 2, "W"));
    assert!(c.down("+forward"));
    start(&mut c);
    assert!(!c.down("+forward"));
    // K already opens this editor, so moving it needs confirmation.
    let rebind = ["Return", "K", "Return", "Down", "Delete"];
    for name in rebind {
        tap(&mut c, name);
        assert_eq!(c.binds, original);
    }
    tap(&mut c, "Escape");
    assert!(!c.captured());
    start(&mut c);
    apply(&mut c);
    assert_eq!(c.binds, original, "discarded draft leaked on reopen");
    start(&mut c);
    for name in rebind {
        tap(&mut c, name);
    }
    apply(&mut c);
    let mut expected = original;
    expected.remove("w");
    expected.remove("s");
    expected.insert("k".into(), "+forward".into());
    assert_eq!(c.binds, expected);
    assert!(!c.down("+forward") && c.actions.is_empty());
    c.event(&Event::sample(0, 2, "K"));
    assert!(c.down("+forward"));
    c.event(&Event::sample(0, 3, "K"));
    assert!(!c.down("+forward"));
}

#[test]
fn write_only_the_slot_overrides_needed_for_roundtrip() {
    let mut c = Console::new("", false);
    let mut out = String::new();
    c.run("bindslot mouse1 2; bindslot q 1; bindslot mwheeldown 3; bindslot w 1");
    c.write_slot_overrides(&mut out);
    assert_eq!(out, "");
    c.run("unbind w; bind k +forward; bindslot k 3");
    c.write_slot_overrides(&mut out);
    assert_eq!(out, "bindslot k 3\n");
    let mut restored = Console::new("", false);
    restored.run("unbind w; bind k +forward");
    restored.run(out.trim());
    start(&mut restored);
    assert_eq!(restored.bindings.slots[1], [None, None, Some("k".into())]);
}

#[test]
fn alternate_does_not_displace_primary_and_can_be_cleared() {
    for select in ["Right", "Tab"] {
        let mut c = Console::new("surf_live", false);
        let mut expected = c.binds.clone();
        start(&mut c);
        for name in [select, "Return", "J"] {
            tap(&mut c, name);
        }
        assert_eq!(c.binds, expected);
        apply(&mut c);
        expected.insert("j".into(), "+forward".into());
        assert_eq!(c.binds, expected);
        start(&mut c);
        tap(&mut c, select);
        tap(&mut c, "Delete");
        assert_eq!(c.binds, expected);
        apply(&mut c);
        expected.remove("j");
        assert_eq!(c.binds, expected);
    }
}

fn wheel(c: &mut Console, dy: f32) {
    let mut e = Event::sample(0, 8, "");
    e.dy = dy;
    c.event(&e);
}

fn pointer(c: &mut Console, kind: i32, x: f32, y: f32) {
    let mut e = Event::sample(0, kind, "");
    e.key = 1;
    e.x = x;
    e.y = y;
    c.event(&e);
}

fn click(c: &mut Console, [x, y, w, h]: Rect) {
    for kind in [6, 7] {
        pointer(c, kind, x + w / 2., y + h / 2.);
    }
}

#[test]
fn k_opens_on_keys_with_settings_one_notch_above_even_when_maximized() {
    let c = &mut Console::new("surf_live", false);
    for panel in [
        super::super::window::DEFAULT,
        [0., 0., 600., 360.],
        [0., 0., 2560., 1600.],
    ] {
        c.windows.menu = panel;
        tap(c, "K");
        assert!(c.bindings.open && !c.bindings.tuning);
        let l = c.bindings.layout;
        let forward = [l.col[0], l.list[1] + l.row, l.width, l.row];
        assert!(c.bindings.thumb().0 > l.track[1]);
        wheel(c, 1.);
        assert!(c.bindings.tuning && !c.wheel);
        assert_eq!(c.bindings.thumb().0, l.track[1]);
        let keys = c.bindings.keys();
        assert!(keys.list[1] > l.list[1]);
        click(
            c,
            [keys.col[0], keys.list[1] + keys.row, keys.width, keys.row],
        );
        assert!(c.bindings.mode == Mode::Capture && c.bindings.row == 1);
        tap(c, "Escape");
        wheel(c, -1.);
        assert!(!c.bindings.tuning && c.bindings.first == 0);
        click(c, forward);
        assert!(c.bindings.mode == Mode::Capture && c.bindings.row == 1);
        tap(c, "Escape");
        click(c, c.bindings.hint());
        assert!(c.bindings.tuning);
        tap(c, "Escape");
    }
    c.run("unbind k");
    tap(c, "K");
    assert!(!c.captured());
}

#[test]
fn slider_drag_tracks_outside_and_stays_in_the_draft() {
    let c = &mut Console::new("surf_live", false);
    start(c);
    wheel(c, 1.);
    for (i, (min, mid, max)) in [(0., 0.5, 1.), (20., 220., 420.)].into_iter().enumerate() {
        let slider = c.bindings.slider(i);
        let (x, w) = slider.span();
        let y = slider.track[1] + 16.;
        pointer(c, 6, x, y);
        assert_eq!(c.bindings.values[i], min);
        assert_eq!(SETTINGS[i].fraction(min), 0.);
        pointer(c, 5, x + w + 300., y - 100.);
        assert_eq!(c.bindings.values[i], max);
        assert_eq!(SETTINGS[i].fraction(max), 1.);
        pointer(c, 7, x + w / 2., y);
        assert_eq!(c.bindings.values[i], mid);
        assert_eq!(SETTINGS[i].fraction(mid), 0.5);
        assert!(c.bindings.drag.is_none());
    }
    tap(c, "Escape");
    start(c);
    assert_eq!(c.bindings.values, [0.5, 60.]);
    assert!(!c.bindings.changed());
}

#[test]
fn arrows_and_typed_numbers_share_the_slider_limits() {
    let c = &mut Console::new("surf_live", false);
    start(c);
    wheel(c, 1.);
    for (i, min, max, invalid) in [
        (0, 0., 1., "1.01"),
        (1, 20., 420., "19.9"),
        (1, 20., 420., "420.1"),
    ] {
        for (value, key) in [(min, "Left"), (max, "Right")] {
            click(c, c.bindings.slider(i).number);
            c.event(&Event::sample(0, 4, &value.to_string()));
            tap(c, "Return");
            tap(c, key);
            assert_eq!(c.bindings.values[i], value);
        }
        click(c, c.bindings.slider(i).number);
        c.event(&Event::sample(0, 4, invalid));
        click(c, c.bindings.layout.apply);
        assert!(c.bindings.open && !c.bindings.note.is_empty());
        tap(c, "Escape");
        assert_eq!(c.bindings.values[i], max);
    }
    apply(c);
    assert_eq!([c.num("sensitivity"), c.num("cl_yawspeed")], [1., 420.]);
}

#[test]
fn exact_values_keep_their_precision_and_apply_together() {
    let c = &mut Console::new("surf_live", false);
    let original = c.binds.clone();
    start(c);
    wheel(c, 1.);
    click(c, c.bindings.slider(0).number);
    c.event(&Event::sample(0, 4, "0.125"));
    tap(c, "Left");
    c.event(&Event::sample(0, 4, "3"));
    click(c, c.bindings.slider(1).number);
    c.event(&Event::sample(0, 4, "419.25"));
    assert_eq!(c.num("sensitivity"), 0.5);
    assert_eq!(c.num("cl_yawspeed"), 60.);
    click(c, c.bindings.layout.apply);
    assert!(!c.captured() && c.dirty);
    assert_eq!(c.num("sensitivity"), 0.1235);
    assert_eq!(c.num("cl_yawspeed"), 419.25);
    assert_eq!(c.binds, original);
    assert!(c.bind_columns.is_empty(), "look settings rewrote key slots");
    start(c);
    assert_eq!(c.bindings.values, [0.1235, 419.25]);
    assert!(!c.bindings.tuning);
}

#[test]
fn invalid_numbers_and_focus_loss_never_leak_or_capture_keys() {
    let c = &mut Console::new("surf_live", false);
    c.run("sensitivity 1.23; cl_yawspeed 130");
    start(c);
    tap(c, "PageUp");
    for input in [".", "32001"] {
        tap(c, "Return");
        c.event(&Event::sample(0, 4, input));
        click(c, c.bindings.layout.apply);
        assert!(!c.bindings.note.is_empty() && c.bindings.open);
        tap(c, "Escape");
        assert!(c.bindings.mode == Mode::Browse);
    }
    tap(c, "Down");
    tap(c, "Return");
    c.event(&Event::sample(0, 4, "222"));
    c.event(&Event::sample(0, 9, ""));
    assert_eq!(c.bindings.values, [1.23, 130.]);
    tap(c, "Right");
    assert_eq!(c.bindings.values, [1.23, 131.]);
    click(c, c.bindings.layout.extra);
    tap(c, "Return");
    assert_eq!(c.bindings.values, [0.5, 60.]);
    apply(c);
    assert_eq!(c.num("sensitivity"), 0.5);
    assert_eq!(c.num("cl_yawspeed"), 60.);
}

#[test]
fn existing_key_requires_explicit_confirmation_before_apply() {
    for confirm in [false, true] {
        let mut c = Console::new("surf_live", false);
        let mut expected = c.binds.clone();
        start(&mut c);
        tap(&mut c, "Return");
        tap(&mut c, "S");
        assert!(!c.down("+back"));
        tap(&mut c, if confirm { "Return" } else { "Escape" });
        assert!(c.bindings.open);
        assert_eq!(c.binds, expected);
        apply(&mut c);
        if confirm {
            expected.remove("w");
            expected.insert("s".into(), "+forward".into());
        }
        assert_eq!(c.binds, expected);
    }
}

#[test]
fn focus_loss_and_escape_cancel_listening_without_closing_menu() {
    for focus_lost in [false, true] {
        let mut c = Console::new("surf_live", false);
        let original = c.binds.clone();
        start(&mut c);
        tap(&mut c, "Return");
        if focus_lost {
            c.event(&Event::sample(0, 9, ""));
        } else {
            tap(&mut c, "Escape");
        }
        assert!(c.bindings.open && c.captured());
        tap(&mut c, "Z");
        apply(&mut c);
        assert_eq!(c.binds, original);
    }
}

#[test]
fn picker_shortcut_returns_to_picker_not_game() {
    let mut c = Console::new("surf_live", false);
    let original = c.binds.clone();
    tap(&mut c, "Escape");
    assert!(c.picker.open);
    tap(&mut c, "F2");
    assert!(c.bindings.open && c.captured());
    tap(&mut c, "Delete");
    tap(&mut c, "Escape");
    assert!(c.picker.open && !c.bindings.open && c.captured());
    assert_eq!(c.binds, original);
    tap(&mut c, "Escape");
    assert!(!c.captured());
}

#[test]
fn wheel_can_jump_but_cannot_become_a_stuck_movement_key() {
    for (dy, button) in [(1., "mwheelup"), (-1., "mwheeldown")] {
        for jump in [false, true] {
            let mut c = Console::new("surf_live", false);
            c.run("unbind mwheelup; unbind mwheeldown");
            let mut expected = c.binds.clone();
            start(&mut c);
            if jump {
                for _ in 0..4 {
                    tap(&mut c, "Down");
                }
            }
            tap(&mut c, "Right");
            tap(&mut c, "Return");
            let mut wheel = Event::sample(0, 8, "");
            wheel.dy = dy;
            c.event(&wheel);
            assert!(!c.wheel && !c.down("+forward"));
            assert_eq!(c.binds, expected);
            if jump {
                expected.insert(button.to_owned(), "+jump".into());
            }
            // A rejected capture may keep listening. Cancel it, or close if
            // capture has already ended, before checking the saved bindings.
            if !jump {
                tap(&mut c, "Escape");
            }
            if c.bindings.open {
                apply(&mut c);
            }
            assert_eq!(c.binds, expected);
            c.event(&wheel);
            assert_eq!(c.wheel, jump);
            assert!(!c.down("+forward"));
        }
    }
}
