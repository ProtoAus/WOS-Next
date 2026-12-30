// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn pointer(c: &mut Console, kind: i32, x: f32, y: f32, clicks: i32) {
    let mut e = Event::sample(0, kind, "");
    e.key = 1;
    e.x = x;
    e.y = y;
    e.clicks = clicks;
    c.event(&e);
}

fn drag(c: &mut Console, x: f32, y: f32, dx: f32, dy: f32) {
    pointer(c, 6, x, y, 1);
    pointer(c, 5, x + dx, y + dy, 0);
    pointer(c, 7, x + dx, y + dy, 1);
    assert!(c.windows.drag.is_none());
}

#[test]
fn shared_header_and_edges_move_resize_and_restore_at_odd_resolutions() {
    let c = &mut Console::new("", false);
    c.resize([1471., 875.]);
    c.picker.open = true;
    let [x, y, w, h] = c.picker.layout.panel;
    drag(c, x + 60., y + 19., -90.2, -17.4);
    let moved = [x - 90., y - 17., w, h];
    assert_eq!(c.picker.layout.panel, moved);
    c.open_bindings();
    assert_eq!(c.bindings.layout.panel, moved);
    drag(c, moved[0] + w - 1., moved[1] + h - 1., 101.1, -81.);
    let larger = [moved[0], moved[1], w + 101., h - 81.];
    assert_eq!(c.bindings.layout.panel, larger);
    assert_eq!(c.picker.layout.panel, larger);
    pointer(c, 6, larger[0] + 80., larger[1] + 18., 2);
    assert_eq!(c.bindings.layout.panel, [0., 0., 1471., 875.]);
    c.resize([1280., 720.]);
    assert_eq!(c.bindings.layout.panel, [0., 0., 1280., 720.]);
    pointer(c, 6, 80., 18., 2);
    assert_eq!(c.bindings.layout.panel, fit(larger, c.screen()));
    c.event(&Event::sample(0, 2, "Escape"));
    assert!(c.picker.open);
    assert_eq!(c.picker.layout.panel, fit(larger, c.screen()));
    // The discarded key draft takes its layout with it. Reopening must use the picker rect.
    c.open_bindings();
    assert_eq!(c.picker.layout.panel, c.bindings.layout.panel);
    assert_eq!(c.num("vid_height"), 720.);
}

#[test]
fn console_drag_snaps_and_does_not_change_menu_or_eat_editing() {
    let c = &mut Console::new("", false);
    c.toggle();
    let [x, y, w, h] = c.rect();
    drag(c, x + 80., y + 16., -54.2, 31.9);
    assert_eq!(c.rect(), [x - 54., y + 32., w, h]);
    drag(c, x - 54., y + 33., 32.2, 12.8);
    assert_eq!(c.rect(), [x - 22., y + 45., w - 32., h - 13.]);
    assert_eq!(c.picker.layout.panel, DEFAULT);
    c.event(&Event::sample(0, 4, "echo test"));
    assert_eq!(c.input, "echo test");
    let [x, y, _, _] = close(c.rect());
    pointer(c, 6, x + 4., y + 4., 1);
    assert!(!c.captured());
}
