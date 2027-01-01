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
fn only_automatic_saves_drop_former_defaults() {
    let head = "// WOS Next local settings\n";
    let old = format!("{head}seta hud_boarding \"1\"\nseta hud_timer_y \"0.0405\"\n");
    let new = format!("{old}seta hud_keys_size \"1.5\"\n");
    let count = |file, data: &str| super::super::former_defaults(file, data).len();
    assert_eq!(count("cfg/config.cfg", &old), 2);
    assert_eq!(count("cfg/config.cfg", &new), 1);
    assert_eq!(count("cfg/mine.cfg", &new), 0);
    assert_eq!(count("cfg/config.cfg", &new[head.len()..]), 0);
}

#[test]
fn menu_controls_stay_inside_and_apart_at_every_size() {
    let apart = |a: Rect, b: Rect| {
        a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1]
    };
    for [w, h] in [MIN_MENU, [DEFAULT[2], DEFAULT[3]], [1920., 1200.]] {
        for keys in [false, true] {
            let panel = [40., 30., w, h];
            let l = Layout::new(panel, keys);
            let mut parts = vec![l.close, l.extra, l.list, l.track, l.apply];
            if keys {
                parts.push(l.cancel);
                for x in l.col {
                    let cell = [x, l.list[1], l.width, l.row];
                    assert!(x >= l.list[0] + 180. && x + l.width <= l.list[0] + l.list[2]);
                    assert!(parts[3..].iter().all(|&p| apart(p, cell)));
                }
            } else {
                parts.extend([l.search, l.hud]);
                parts.extend((0..3).map(|i| l.tab(i)));
                assert!(l.clear[0] > l.search[0] && !apart(l.clear, l.search));
            }
            for (i, &a) in parts.iter().enumerate() {
                assert!(a[0] >= panel[0] && a[0] + a[2] <= panel[0] + w, "{a:?}");
                assert!(a[1] >= panel[1] && a[1] + a[3] <= panel[1] + h, "{a:?}");
                assert!(parts[..i].iter().all(|&b| apart(a, b)), "{i} {a:?} {w}x{h}");
            }
            assert!(l.row >= if keys { 30. } else { 26. } && l.rows >= 7);
            assert!(!keys || l.width <= 126.);
        }
    }
}

#[test]
fn console_prompt_and_caret_share_the_scrolled_text_origin() {
    let mut c = Console::new("", false);
    c.toggle();
    for px in [12, 19, 38] {
        c.run(&format!("con_textsize {px}"));
        c.input = "a".repeat(256);
        c.cursor = c.input.len();
        let (start, range) = c.input_layout();
        let cell = crate::ui::cell(px as f32);
        let gap = start - INSET - TEXT - cell;
        assert!((4.0..=10.0).contains(&gap));
        assert!(range.start > 0);
        assert_eq!(c.input_column(start - 1.), range.start);
        assert_eq!(c.input_column(start + cell), range.start + 1);
        assert_eq!(c.input_column(c.rect()[2]), range.end);
    }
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
