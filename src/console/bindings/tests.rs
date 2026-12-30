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
    for name in ["Return", "K", "Down", "Delete"] {
        tap(&mut c, name);
        assert_eq!(c.binds, original);
    }
    tap(&mut c, "Escape");
    assert!(!c.captured());
    start(&mut c);
    apply(&mut c);
    assert_eq!(c.binds, original, "discarded draft leaked on reopen");
    start(&mut c);
    for name in ["Return", "K", "Down", "Delete"] {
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
        for name in [select, "Return", "Z"] {
            tap(&mut c, name);
        }
        assert_eq!(c.binds, expected);
        apply(&mut c);
        expected.insert("z".into(), "+forward".into());
        assert_eq!(c.binds, expected);
        start(&mut c);
        tap(&mut c, select);
        tap(&mut c, "Delete");
        assert_eq!(c.binds, expected);
        apply(&mut c);
        expected.remove("z");
        assert_eq!(c.binds, expected);
    }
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
