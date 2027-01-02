// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

pub(in crate::console) fn press(c: &mut Console, key: i32) {
    for kind in [12, 13] {
        let mut e = Event::new(kind, "");
        e.key = key;
        c.event(&e);
    }
}
fn hold(c: &mut Console, key: i32, down: bool) {
    let mut e = Event::new(if down { 12 } else { 13 }, "");
    e.key = key;
    c.event(&e);
}
fn frames(c: &mut Console, n: u64) {
    for _ in 0..n {
        let now = c.pad.now + 16_000_000;
        let sticks = c.pad.sticks;
        c.pad_frame(now, 0.016, sticks);
    }
}
fn console() -> Console {
    let mut c = Console::new("surf_live", false);
    c.resize([1280., 800.]);
    c.pad_device(Some(Style::Deck), "Steam Deck");
    c
}

#[test]
fn buttons_are_binds_and_the_shoulders_turn_at_their_own_speed() {
    let mut c = console();
    c.run("cl_yawspeed 60; joy_turnspeed 150");
    hold(&mut c, LB, true);
    assert_eq!(c.turning(), 150.);
    hold(&mut c, LB, false);
    hold(&mut c, RB, true);
    assert_eq!(c.turning(), -150.);
    hold(&mut c, RB, false);
    c.event(&Event::new(2, "Q"));
    assert_eq!(c.turning(), 60.);
    c.event(&Event::new(3, "Q"));
    assert_eq!(c.turning(), 0.);
    for (key, action) in [
        (11, "sl_save "),
        (12, "sl_load"),
        (13, "sl_prev "),
        (14, "sl_next "),
    ] {
        press(&mut c, key);
        assert_eq!(c.actions.pop_front().as_deref(), Some(action));
    }
    assert!(c.actions.is_empty());
    c.run("bind pad_a +duck; bind pad_l4 noclip");
    hold(&mut c, A, true);
    assert!(c.down("+duck") && !c.down("+jump"));
    // Pulled out while held: nothing stays pressed.
    c.event(&Event::new(14, ""));
    assert!(!c.down("+duck"));
    press(&mut c, 17);
    assert_eq!(c.actions.pop_front().as_deref(), Some("noclip "));
}

#[test]
fn start_is_the_menu_and_back_never_quits() {
    let mut c = console();
    c.run("bind pad_start quit");
    press(&mut c, START);
    assert!(c.picker.open && c.actions.is_empty());
    press(&mut c, B);
    assert!(!c.picker.open && c.actions.is_empty());
    press(&mut c, START);
    press(&mut c, START);
    assert!(!c.picker.open && !c.captured());
    c.picker.launch = true;
    press(&mut c, START);
    for key in [B, START, B] {
        press(&mut c, key);
        assert!(c.picker.open && c.actions.is_empty());
    }
}

#[test]
fn what_is_ahead_wins_over_what_is_nearer_to_the_side() {
    let from = [100., 100., 80., 30.];
    let at = [140., 115.];
    let d = |to, dir| distance(from, at, to, dir);
    let (ahead, aside) = ([400., 100., 80., 30.], [190., 200., 80., 30.]);
    assert!(d(ahead, Dir::Right).unwrap() < d(aside, Dir::Right).unwrap());
    assert!(d(ahead, Dir::Left).is_none() && d(ahead, Dir::Up).is_none());
    assert!(d([0., 200., 1280., 400.], Dir::Down).unwrap() < 100.);
}

#[test]
fn every_button_of_the_hud_editor_can_be_reached() {
    let mut c = console();
    c.run("hud_edit");
    frames(&mut c, 1);
    press(&mut c, 12);
    let targets = c.pad_targets();
    assert!(targets.len() > 15);
    // Walk from thing to thing in all four directions, as a player could.
    let mut seen: Vec<Spot> = vec![];
    let mut todo = vec![(c.pad.want.unwrap(), c.pad.at, c.pad.focus.unwrap())];
    while let Some((spot, at, rect)) = todo.pop() {
        if seen.contains(&spot) {
            continue;
        }
        seen.push(spot);
        for dir in [Dir::Up, Dir::Down, Dir::Left, Dir::Right] {
            (c.pad.want, c.pad.at, c.pad.focus) = (Some(spot), at, Some(rect));
            c.pad_move(Screen::Hud, dir);
            todo.push((c.pad.want.unwrap(), c.pad.at, c.pad.focus.unwrap()));
        }
    }
    for (spot, rect) in targets {
        assert!(seen.contains(&spot), "{spot:?} at {rect:?}");
    }
}

#[test]
fn a_hud_part_is_carried_with_the_stick() {
    use crate::ui::place::{Part, Place};
    let mut c = console();
    c.run("hud_edit");
    let [x, y, w, h] = Place::new(&c).spot(Part::Keys).rect;
    frames(&mut c, 1);
    c.pad_wake();
    c.pad_point([x + w / 2., y + h / 2.]);
    c.pad.want = c.pad_spot(c.pad.at);
    hold(&mut c, A, true);
    c.pad.sticks = [[-1., -1.], [0.; 2]];
    frames(&mut c, 12);
    c.pad.sticks = [[0.; 2]; 2];
    hold(&mut c, A, false);
    let to = Place::new(&c).spot(Part::Keys).rect;
    assert!(to[0] < x - 60. && to[1] < y - 60., "{to:?}");
    press(&mut c, B);
    assert!(!c.hud.open);
}

#[test]
fn the_controller_page_opens_first_and_comes_and_goes_with_it() {
    let mut c = Console::new("surf_live", false);
    c.run("keybinds");
    assert!(!c.bindings.page.open);
    c.pad_device(Some(Style::Xbox), "Pad");
    assert!(c.bindings.page.open);
    c.pad_device(None, "");
    assert!(c.bindings.open && !c.bindings.page.open);
    c.pad_device(Some(Style::Xbox), "Pad");
    press(&mut c, LB);
    assert!(!c.bindings.page.open);
    press(&mut c, RB);
    assert!(c.bindings.page.open);
    press(&mut c, B);
    assert!(!c.bindings.open && !c.captured());
    c.run("keybinds");
    assert!(c.bindings.page.open);
}

#[test]
fn settings_and_buttons_change_with_the_controller_alone() {
    use crate::console::bindings::{ROWS, controller::Line};
    let mut c = console();
    let keys = c.binds.clone();
    c.run("keybinds");
    // Look speed is first: two steps up.
    press(&mut c, 14);
    press(&mut c, 14);
    let row = (c.bindings.page.lines.iter())
        .position(|l| matches!(l, Line::Bind(i) if ROWS[*i].1 == "+jump"))
        .unwrap();
    for _ in 0..60 {
        if c.bindings.page.line == row {
            break;
        }
        press(&mut c, 12);
    }
    assert_eq!(c.bindings.page.line, row);
    // Jump has A and RT. The third one becomes LB, which turns left now.
    press(&mut c, 13);
    press(&mut c, A);
    press(&mut c, START); // never bound: out of it again
    press(&mut c, A);
    press(&mut c, LB);
    assert!(c.bindings.note.contains("Turn left"));
    press(&mut c, A);
    assert!(c.bindings.note.is_empty());
    assert_eq!(c.num("joy_yaw"), 200.);
    press(&mut c, B);
    assert!(!c.captured());
    assert_eq!(c.num("joy_yaw"), 210.);
    assert_eq!(c.binds["pad_lb"], "+jump");
    for (key, cmd) in &keys {
        if key != "pad_lb" {
            assert_eq!(&c.binds[key], cmd);
        }
    }
    // Y takes nothing over.
    c.run("keybinds");
    press(&mut c, 14);
    press(&mut c, Y);
    assert_eq!(c.num("joy_yaw"), 210.);
    // View, then yes: all of it as it was, and the keyboard is left alone.
    c.run("bind w +jump; keybinds");
    press(&mut c, BACK);
    press(&mut c, A);
    press(&mut c, B);
    assert_eq!(c.num("joy_yaw"), 200.);
    assert_eq!(c.binds["pad_lb"], "+left");
    assert_eq!(c.binds["w"], "+jump");
}

#[test]
fn keyboard_defaults_leave_the_controller_alone() {
    let mut c = console();
    c.run("bind pad_x noclip; bind w +jump; keybinds");
    press(&mut c, LB);
    press(&mut c, BACK);
    press(&mut c, A);
    press(&mut c, B);
    assert_eq!(c.binds["w"], "+forward");
    assert_eq!(c.binds["pad_x"], "noclip");
}

#[test]
fn a_saved_controller_survives_a_restart() {
    let mut c = console();
    c.run("joy_air_back 60; joy_inverty 1; unbind pad_y; bind pad_x noclip");
    for bad in ["joy_trigger 0", "joy_airstrafe 2", "joy_air_back -1"] {
        let lines = c.lines.len();
        c.run(bad);
        assert!(c.lines.len() > lines && c.lines.back().unwrap().starts_with("error"));
    }
    assert_eq!((c.num("joy_air_back"), c.num("joy_trigger")), (60., 0.35));
    assert!(!c.binds.contains_key("pad_y"));
}

#[test]
fn the_mouse_takes_over_when_it_moves_and_not_when_it_shivers() {
    let mut c = console();
    press(&mut c, START);
    press(&mut c, 12);
    assert!(c.pad.active);
    let mouse = |c: &mut Console, x: f32| {
        let mut e = Event::new(5, "");
        (e.x, e.y) = (x, 300.);
        c.event(&e);
    };
    mouse(&mut c, 500.);
    mouse(&mut c, 503.);
    assert!(c.pad.active);
    mouse(&mut c, 540.);
    assert!(!c.pad.active && c.pad_hints().is_empty());
    press(&mut c, 12);
    assert!(c.pad.active && !c.pad_hints().is_empty());
}

#[test]
fn a_held_direction_repeats_after_a_moment() {
    let mut c = console();
    c.run("keybinds");
    frames(&mut c, 1);
    let at = |c: &Console| c.bindings.page.line;
    let from = at(&c);
    hold(&mut c, 12, true);
    assert_eq!(at(&c), from + 1);
    frames(&mut c, 18); // 0.29 s
    assert_eq!(at(&c), from + 1);
    frames(&mut c, 20);
    assert!(at(&c) > from + 3);
    hold(&mut c, 12, false);
    let stopped = at(&c);
    frames(&mut c, 40);
    assert_eq!(at(&c), stopped);
    // The sticks are there to be tried out beside their pictures.
    c.pad.sticks = [[0.9, -0.9], [0.9; 2]];
    frames(&mut c, 60);
    assert!(at(&c) == stopped && !c.bindings.changed());
    press(&mut c, LB);
    let from = c.bindings.row;
    c.pad.sticks = [[0.1, 0.9], [0.; 2]];
    frames(&mut c, 60);
    assert!(c.bindings.row > from);
}

#[test]
fn names_are_unique_and_every_style_has_one() {
    for (i, (key, bind, labels)) in BUTTONS.iter().enumerate() {
        assert!(is_button(bind) && labels.iter().all(|l| !l.is_empty()));
        assert!(!BUTTONS[..i].iter().any(|(k, b, _)| k == key || b == bind));
        assert!(crate::console::valid_key(bind));
    }
    assert_eq!(Style::PlayStation.label(A), "Cross");
    assert_eq!(Style::Deck.legend("pad_lb"), Some("L1"));
}

#[cfg(all(feature = "rooms", feature = "menu-web"))]
#[test]
fn an_update_can_be_taken_without_a_keyboard() {
    let mut c = console();
    press(&mut c, RS); // in the game it is just a button
    c.update_hint = Some(("Update alpha.9 ready    F8".into(), true));
    press(&mut c, RS);
    assert!(!c.update_key);
    assert!(c.pad_update("F8").ends_with("then R3"));
    press(&mut c, START);
    assert!(c.pad_hints().contains(&(RS, "Update")));
    assert_eq!(c.pad_update("ready    F8"), "ready    R3");
    press(&mut c, RS);
    assert!(std::mem::take(&mut c.update_key));
    c.update_hint = None;
    press(&mut c, RS);
    assert!(!c.update_key);
}

#[test]
fn the_replay_viewer_and_a_board_without_times_are_controlled_by_buttons() {
    let mut c = console();
    c.watch.open = true;
    c.pad_wake();
    assert!(c.captured() && c.pad_hints().contains(&(A, "Pause")));
    for (key, sent) in [(A, "pause"), (LB, "tick -1"), (RB, "tick 1"), (LT, "to 0")] {
        press(&mut c, key);
        let line = format!("{:?}", c.actions.drain(..).collect::<Vec<_>>());
        assert!(line.contains(sent), "{key}: {line}");
    }
    c.pad.sticks = [[0., -1.], [0.; 2]];
    frames(&mut c, 2);
    assert!(
        c.down("+forward"),
        "the free camera flies with the left stick"
    );
    c.pad.sticks = [[0.; 2]; 2];
    frames(&mut c, 2);
    assert!(!c.down("+forward"));
    c.watch.open = false;
    press(&mut c, BACK);
    assert!(c.board.pinned);
    assert_eq!(c.pad_hints(), [(B, "Back")]);
    press(&mut c, B);
    assert!(!c.board.open && !c.captured());
}

#[cfg(feature = "rooms")]
#[test]
fn the_first_question_can_be_answered_by_controller() {
    use crate::console::browser::Browser;
    for (typed, button, name) in [("Skye", A, "Skye"), ("Sk", B, "Player")] {
        let mut c = console();
        c.browser = Some(Box::new(Browser::new(false)));
        (c.picker.open, c.picker.launch) = (true, true);
        c.greet();
        press(&mut c, START);
        press(&mut c, 12);
        press(&mut c, A); // nothing typed yet
        assert_eq!(c.pad_screen(), Screen::Name);
        assert!(c.pad_hints().contains(&(B, "Play as a guest")));
        c.event(&Event::new(4, typed)); // Steam's keyboard
        press(&mut c, button);
        assert_eq!(c.pad_screen(), Screen::Browser);
        assert_eq!((c.player(), c.on("name_asked")), (name, true));
        assert!(c.actions.is_empty());
    }
}

#[cfg(all(feature = "rooms", feature = "menu-web"))]
#[test]
fn steam_is_linked_by_controller() {
    use crate::{
        console::browser::Browser,
        official::{Ask, State},
    };
    let mut c = console();
    c.browser = Some(Box::new(Browser::new(false)));
    (c.picker.open, c.picker.launch) = (true, true);
    c.link_state(State::Off);
    assert!(c.open_link());
    assert_eq!(c.pad_screen(), Screen::Link);
    press(&mut c, START); // the controller is in use now, and nothing else happens
    assert_eq!(c.pad_hints(), [(A, "Link Steam"), (B, "Not now")]);
    press(&mut c, A);
    assert_eq!(c.link_asks(), [Ask::Link]);
    c.link_state(State::Number {
        name: "Skye".into(),
        was: String::new(),
    });
    assert!(c.pad_hints().contains(&(X, "Delete")));
    c.event(&Event::new(4, "12")); // Steam's keyboard
    press(&mut c, 14); // right: another digit
    press(&mut c, 11); // up
    press(&mut c, 14);
    press(&mut c, A);
    assert_eq!(c.link_asks(), [Ask::Number("1210".into())]);
    c.link_state(State::Linked("Skye".into()));
    press(&mut c, START);
    press(&mut c, B);
    assert_eq!(c.pad_screen(), Screen::Browser);
}
