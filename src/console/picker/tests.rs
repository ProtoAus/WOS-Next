// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn catalog(n: usize) -> Console {
    let mut c = Console::new("surf_live", false);
    let names = ["surf_live", "surf_anubis", "surf_anubis"]
        .into_iter()
        .map(String::from)
        .chain((0..n).rev().map(|i| format!("surf_QA-{i:02}")));
    c.picker.populate(&c.level, names);
    c
}
fn key(c: &mut Console, name: &str) {
    c.event(&Event::sample(0, 2, name));
}
fn click(x: f32, y: f32, clicks: i32) -> Event {
    let mut e = Event::sample(0, 6, "");
    (e.key, e.x, e.y, e.clicks) = (1, x, y, clicks);
    e
}

#[test]
fn compound_actions_are_owned_by_the_physical_key() {
    let mut c = catalog(1);
    c.run(r#"bind x "+JuMp; echo once; +DUCK"; bind y +jump"#);
    key(&mut c, "X");
    assert!(c.down("+jump") && c.down("+duck"));
    let mut repeat = Event::sample(0, 2, "X");
    repeat.clicks = 1;
    c.event(&repeat);
    assert_eq!(c.lines.iter().filter(|line| *line == "once").count(), 1);
    key(&mut c, "Y");
    c.run("bind x +attack");
    c.event(&Event::sample(0, 3, "X"));
    assert!(!c.down("+duck") && c.down("+jump"));
    c.event(&Event::sample(0, 3, "Y"));
    assert!(!c.down("+jump"));
    c.run(r#"alias launch "+Jump; +Duck"; bind x launch"#);
    key(&mut c, "X");
    assert!(c.down("+jump") && c.down("+duck"));
    c.event(&Event::sample(0, 9, ""));
    assert!(!c.down("+jump") && !c.down("+duck"));
}

#[test]
fn cheat_settings_revert_even_if_switching_back_on() {
    let mut c = catalog(1);
    c.run("sv_cheats 1; host_timescale 2; r_fullbright 1");
    assert_eq!(c.num("host_timescale"), 2.);
    assert!(c.on("r_fullbright"));
    c.run("sv_cheats 0; sv_cheats 0.5");
    assert!(!c.on("sv_cheats"));
    c.run("host_timescale 4; sv_cheats 1");
    c.run("sv_cheats 1");
    assert_eq!(c.num("host_timescale"), 1.);
    assert!(!c.on("r_fullbright"));
}

#[test]
fn escape_releases_movement_and_tilde_switches_to_console() {
    let mut c = catalog(1);
    key(&mut c, "W");
    let mut wheel = Event::sample(0, 8, "");
    wheel.dy = 1.;
    c.event(&wheel);
    assert!(c.down("+forward") && c.wheel);
    key(&mut c, "Escape");
    assert!(c.captured() && c.picker.open && !c.visible);
    assert!(!c.down("+forward") && !c.wheel);
    let mut repeat = Event::sample(0, 2, "Escape");
    repeat.clicks = 1;
    c.event(&repeat);
    key(&mut c, "W");
    key(&mut c, "V");
    assert!(c.picker.open && !c.down("+forward") && c.actions.is_empty());
    key(&mut c, "Escape");
    assert!(!c.captured());
    c.run("mapmenu");
    assert!(c.picker.open);
    let mut grave = Event::sample(0, 2, "~");
    grave.key = 53;
    c.event(&grave);
    assert!(c.visible && !c.picker.open);
    key(&mut c, "Escape");
    assert!(!c.captured());
}

#[test]
fn launcher_recovers_from_errors_console_and_bindings() {
    let mut c = Console::new("", false);
    c.picker.launch = true;
    c.picker.open = true;
    c.picker.populate("", ["local".to_string()].into_iter());
    key(&mut c, "Return");
    assert_eq!(c.actions.pop_front().as_deref(), Some("map local"));
    c.load_failed("bad BSP");
    assert!(c.picker.open && !c.visible);
    assert_eq!(c.picker.error.as_deref(), Some("bad BSP"));
    c.toggle();
    c.run("keybinds");
    assert!(c.bindings.open);
    key(&mut c, "Escape");
    assert!(c.picker.open && !c.visible);
    c.toggle();
    key(&mut c, "Escape");
    assert!(c.picker.open && !c.visible);
    key(&mut c, "Escape");
    assert_eq!(c.actions.pop_front().as_deref(), Some("quit"));
    c.enter_level("local", false);
    assert!(!c.picker.launch && !c.captured());
}

#[test]
fn current_map_tabs_search_and_enter() {
    let mut c = catalog(3);
    key(&mut c, "Escape");
    assert_eq!(c.picker.matches.len(), 5);
    assert!(c.picker.entry(0).unwrap().current);
    key(&mut c, "Return");
    assert!(!c.captured() && c.actions.is_empty());
    key(&mut c, "Escape");
    key(&mut c, "Tab");
    assert_eq!(c.picker.matches.len(), 1);
    assert!(c.picker.entry(0).unwrap().native);
    let tab = c.picker.layout.tab(2);
    c.event(&click(tab[0], tab[1], 1));
    assert_eq!(c.picker.matches.len(), 4);
    assert!(!c.picker.entry(0).unwrap().native);
    key(&mut c, "Tab");
    c.event(&Event::sample(0, 4, "Q;A-0/1"));
    assert_eq!(c.picker.query, "qa-01");
    assert_eq!(c.picker.matches.len(), 1);
    key(&mut c, "Return");
    assert_eq!(c.actions.pop_front().as_deref(), Some("map surf_QA-01"));
    assert!(!c.captured() && c.actions.is_empty());
}

#[test]
fn long_search_empty_results_and_clear() {
    let rows = Layout::default().rows;
    let c = &mut catalog(rows + 4);
    let l = c.picker.layout;
    key(c, "Escape");
    key(c, "End");
    assert_eq!((c.picker.first, c.picker.selected), (6, rows + 5));
    for _ in 0..3 {
        c.event(&Event::sample(0, 4, &"X".repeat(60)));
    }
    assert_eq!(c.picker.query, "x".repeat(128));
    assert!(c.picker.matches.is_empty());
    key(c, "PageDown");
    assert_eq!((c.picker.first, c.picker.selected), (0, 0));
    c.event(&click(l.apply[0], l.apply[1], 1));
    key(c, "Return");
    assert!(c.picker.open && c.actions.is_empty());
    key(c, "Backspace");
    assert_eq!(c.picker.query.len(), 127);
    c.event(&click(l.clear[0], l.clear[1], 1));
    assert!(c.picker.query.is_empty());
    assert_eq!(c.picker.matches.len(), rows + 6);
}

#[test]
fn wheel_drag_and_half_open_row_bounds() {
    let c = &mut catalog(Layout::default().rows + 4);
    let l = c.picker.layout;
    key(c, "Escape");
    let mut wheel = Event::sample(0, 8, "");
    wheel.dy = -1.;
    c.event(&wheel);
    assert_eq!((c.picker.first, c.picker.selected), (3, 3));
    assert!(!c.wheel);
    let mut e = click(l.track[0], c.picker.thumb().0 + 1., 1);
    c.event(&e);
    e.kind = 5;
    e.y = l.track[1] + l.track[3] + 100.;
    c.event(&e);
    assert_eq!((c.picker.first, c.picker.selected), (6, 6));
    e.kind = 7;
    c.event(&e);
    assert!(c.picker.drag.is_none());
    let [x, y, w, h] = l.list;
    c.event(&click(x + w, y, 2));
    c.event(&click(x, y + h, 2));
    assert!(c.picker.open && c.picker.selected == 6 && c.actions.is_empty());
    c.event(&click(x, y + l.row + 0.1, 1));
    assert_eq!(c.picker.selected, 7);
    assert!(c.actions.is_empty());
    c.event(&click(x, y + l.row + 0.1, 2));
    assert_eq!(c.actions.pop_front().as_deref(), Some("map surf_QA-05"));
    assert!(!c.captured() && c.actions.is_empty());
}
