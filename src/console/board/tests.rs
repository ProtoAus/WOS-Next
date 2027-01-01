// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Hit, Offer, date};
use crate::{
    console::Console,
    course::{Kind, display_tests::fixture},
    play::{Game, board::tests::run},
    video::Event,
};

fn game(n: u64) -> (Console, Game) {
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    g.course = Some(fixture());
    let runs = (0..n).map(|i| run(1_798_600_000 + i, 40. + i as f64, Kind::Clean));
    g.times.sample("surf_test", runs.collect());
    (Console::new("surf_test", false), g)
}
fn press(c: &mut Console, kind: i32, key: &str) {
    let mut e = Event::sample(0, kind, key);
    e.key = key.bytes().map(i32::from).sum();
    c.event(&e);
}
fn button(c: &mut Console, kind: i32, which: i32, [x, y]: [f32; 2]) {
    let mut e = Event::sample(0, kind, "");
    (e.key, e.x, e.y, e.clicks) = (which, x, y, i32::from(kind == 6));
    c.event(&e);
}
fn middle([x, y, w, h]: [f32; 4]) -> [f32; 2] {
    [x + w * 0.5, y + h * 0.5]
}
fn hold(c: &mut Console) {
    press(c, 2, "Tab");
    // As if it had been held longer than a tap.
    let since = c.board.since.unwrap();
    c.board.since = since.checked_sub(super::TAP);
}

#[test]
fn held_it_is_a_look_and_tapped_it_stays() {
    let (mut c, _) = game(3);
    hold(&mut c);
    assert!(c.board.open && !c.captured());
    press(&mut c, 2, "W");
    assert!(c.down("+forward"), "the game goes on");
    press(&mut c, 3, "Tab");
    assert!(!c.board.open && c.down("+forward"));
    // A tap: with the pointer, and nothing in the game stays pressed.
    press(&mut c, 2, "Tab");
    press(&mut c, 3, "Tab");
    assert!(c.board.pinned && c.captured() && !c.down("+forward"));
    press(&mut c, 2, "W");
    press(&mut c, 2, "R");
    assert!(!c.down("+forward") && c.actions.is_empty());
    press(&mut c, 2, "Tab");
    assert!(!c.board.open && !c.captured());
    press(&mut c, 3, "Tab");
    assert!(!c.board.open);
    // A right click during a look, then Esc.
    hold(&mut c);
    button(&mut c, 6, 3, [10., 10.]);
    assert!(c.board.pinned && !c.down("+right"));
    press(&mut c, 3, "Tab");
    assert!(c.board.pinned, "letting go is no longer closing");
    press(&mut c, 2, "Escape");
    assert!(!c.board.open && !c.picker.open);
    // Alt-Tab away: no key-up will ever come.
    hold(&mut c);
    c.event(&Event::sample(0, 9, ""));
    assert!(!c.board.open);
    c.run("+showscores");
    assert!(c.board.pinned, "typed");
    c.toggle();
    assert!(!c.board.open && c.visible);
}

#[test]
fn stages_kinds_and_rows_answer_to_keys_and_clicks() {
    let (mut c, g) = game(60);
    c.run("+showscores");
    c.board.sync(&g);
    let b = &c.board;
    let names = b.legs.iter().map(|l| l.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["Main", "Stage 1", "Stage 2", "Stage 3", "Bonus 1"]);
    assert_eq!(b.legs[1].best.as_deref(), Some("0:20.000"));
    assert_eq!((b.lines.len(), b.legs[2].best.as_ref()), (60, None));
    assert_eq!((&*b.lines[1].behind, &*b.lines[0].behind), ("+1.000", ""));
    let watch = |c: &mut Console| c.actions.pop_front();
    press(&mut c, 2, "Down");
    press(&mut c, 2, "Return");
    assert_eq!(watch(&mut c).as_deref(), Some("watch 1 100 0 0"));
    let row = middle(c.board.list.slot(3));
    button(&mut c, 5, 0, row);
    assert_eq!(c.board.hover, Hit::Row(3));
    button(&mut c, 6, 1, row);
    assert_eq!(watch(&mut c).as_deref(), Some("watch 3 100 0 0"));
    let stage = middle(c.board.side.slot(1));
    button(&mut c, 6, 1, stage);
    c.board.sync(&g);
    assert_eq!((c.board.leg, c.board.selected), (1, 0));
    press(&mut c, 2, "Return");
    assert_eq!(watch(&mut c).as_deref(), Some("watch 0 40 0 1"));
    press(&mut c, 2, "S");
    c.board.sync(&g);
    assert!(c.board.segmented && c.board.lines.is_empty());
    press(&mut c, 2, "Return");
    assert!(watch(&mut c).is_none(), "nothing there to watch");
    let clean = middle(c.board.kinds[0]);
    button(&mut c, 6, 1, clean);
    for _ in 0..9 {
        press(&mut c, 2, "Right");
    }
    assert_eq!((c.board.leg, c.board.segmented), (4, false));
    press(&mut c, 2, "Left");
    assert_eq!(c.board.leg, 3);
    c.board.leg = 0;
    c.board.sync(&g);
    // The list scrolls and never past its end.
    let mut wheel = Event::sample(0, 8, "");
    (wheel.x, wheel.y, wheel.dy) = (row[0], row[1], -500.);
    c.event(&wheel);
    let l = c.board.list;
    assert_eq!(l.first, 60 - l.rows);
    press(&mut c, 2, "End");
    assert_eq!(c.board.selected, 59);
    press(&mut c, 2, "Home");
    assert_eq!((c.board.selected, c.board.list.first), (0, 0));
    let [x, y, w, _] = c.board.panel;
    button(&mut c, 6, 1, [x + w - 30., y + 20.]);
    assert!(!c.board.open);
}

#[test]
fn it_opens_at_the_stage_being_flown() {
    let (mut c, mut g) = game(1);
    g.course.as_mut().unwrap().arm(0, 3);
    hold(&mut c);
    c.board.sync(&g);
    assert_eq!(c.board.legs[c.board.leg].name, "Stage 3");
    press(&mut c, 3, "Tab");
    g.course.as_mut().unwrap().arm(1, 1);
    hold(&mut c);
    c.board.sync(&g);
    assert_eq!(c.board.legs[c.board.leg].name, "Bonus 1");
    assert!(c.board.lines.is_empty() && c.board.empty.contains("No times"));
}

#[test]
fn tas_tab_keeps_the_selected_stage() {
    let (mut c, mut g) = game(1);
    g.course.as_mut().unwrap().arm(0, 3);
    c.show_scores(true, true);
    c.board.sync(&g);
    press(&mut c, 2, "T");
    c.board.sync(&g);
    assert!(c.board.tas);
    assert_eq!(c.board.legs[c.board.leg].leg, (0, 3));
    press(&mut c, 2, "Left");
    c.board.sync(&g);
    assert_eq!(c.board.legs[c.board.leg].leg, (0, 2));
}

#[test]
fn dates_are_words() {
    let [day, hour] = date(1_798_600_000);
    assert!(day.ends_with(" Dec 2026"), "{day}");
    assert_eq!((hour.len(), &hour[2..3]), (5, ":"));
}

#[test]
fn hours_fit_where_seconds_do() {
    use crate::play::saves::clock;
    let texts = [52.11, 3599.9996, 9784.0].map(clock);
    assert_eq!(texts, ["0:52.110", "1:00:00.000", "2:43:04.000"]);
    let texts = [0., 4.25, 64.25, 3600., 38_137.98].map(super::behind);
    assert_eq!(texts, ["", "+4.250", "+1:04.250", "+1:00:00", "+10:35:37"]);
}

#[test]
fn a_right_click_on_a_row_offers_its_demoline() {
    let (mut c, g) = game(5);
    c.run("+showscores");
    c.board.sync(&g);
    let row = |c: &Console, i| middle(c.board.list.slot(i));
    let entry = |c: &Console, i| middle(c.board.menu.as_ref().unwrap().slot(i));
    let offers = |c: &Console| c.board.menu.as_ref().map(|m| m.offers.clone());
    let at = row(&c, 3);
    button(&mut c, 6, 3, at);
    assert_eq!(offers(&c), Some(vec![Offer::Watch, Offer::Show]));
    assert!(c.actions.is_empty() && c.board.selected == 3);
    let show = entry(&c, 1);
    button(&mut c, 5, 0, show);
    assert_eq!(c.board.hover, Hit::Menu(1));
    button(&mut c, 6, 1, show);
    let done = c.actions.pop_front();
    assert_eq!(done.as_deref(), Some("demoline 3 100 0 0 4"));
    assert!(c.board.open && c.board.menu.is_none());
    button(&mut c, 6, 3, at);
    let watch = entry(&c, 0);
    button(&mut c, 6, 1, watch);
    let done = c.actions.pop_front();
    assert_eq!(done.as_deref(), Some("watch 3 100 0 0"));
    // A click beside it only ends it, and so does Esc.
    button(&mut c, 6, 3, at);
    let other = row(&c, 0);
    button(&mut c, 6, 1, other);
    assert!(c.board.menu.is_none() && c.actions.is_empty());
    button(&mut c, 6, 3, at);
    press(&mut c, 2, "Escape");
    assert!(c.board.menu.is_none() && c.board.open);
    // A right click on another row moves it there, inside the window.
    button(&mut c, 6, 3, at);
    let [x, y, w, h] = c.board.list.rect;
    let last = [x + w - 1., row(&c, 4)[1]];
    button(&mut c, 6, 3, last);
    let m = c.board.menu.as_ref().unwrap();
    assert!(m.line == 4 && m.rect[0] + m.rect[2] < x + w + 20. && m.rect[1] < y + h);
}

#[test]
fn right_click_public_uses_exact_snapshot_and_does_not_start_watch() {
    use super::{Recording, Replay};
    for tas in [true, false] {
        let (mut c, mut g) = game(2);
        g.tas.allowed = true;
        c.run("+showscores");
        c.board.sync(&g);
        c.board.has_ranked = true;
        c.board.pick_kind(if tas { 2 } else { 3 });
        let rec = if tas {
            Recording::Tas { id: 39, ticks: 600 }
        } else {
            Recording::Ranked {
                id: 39,
                ticks: 600,
                parent: false,
                ms: 9000,
            }
        };
        let l = &mut c.board.lines[1];
        l.replay = if tas {
            Replay::Tas(39)
        } else {
            Replay::Ranked(34)
        };
        l.recording = Some(rec);
        l.player = "Guest".into();
        l.playable = tas;
        let point = middle(c.board.list.slot(1));
        button(&mut c, 6, 3, point);
        let m = c.board.menu.as_ref().unwrap();
        assert_eq!(m.offers.last(), Some(&Offer::Show));
        assert_eq!(m.offers.contains(&Offer::Watch), tas);
        let show = middle(m.slot(usize::from(tas)));
        button(&mut c, 6, 1, show);
        assert!(c.board.open && c.actions.is_empty());
        c.board.lines[1].player = "different row".into();
        g.actions(&mut c);
        let line = &g.demolines.lines[0];
        assert_eq!(
            (line.name.as_str(), line.place),
            ("Guest", if tas { 2 } else { 34 })
        );
        assert!(g.watch.is_none() && !line.ready());
        c.board.lines[1].demoline = rec.colour(&g.demolines, (0, 0));
        // Hide all is offered when there is another line to remove.
        c.board.demolines = 2;
        button(&mut c, 6, 3, point);
        let m = c.board.menu.as_ref().unwrap();
        assert!(m.offers.ends_with(&[Offer::Hide, Offer::HideAll]));
        let hide = middle(m.slot(usize::from(tas)));
        button(&mut c, 6, 1, hide);
        g.actions(&mut c);
        assert!(g.demolines.lines.is_empty());
    }
}

#[test]
fn public_catalogue_entries_alone_do_not_enable_web_times() {
    use crate::console::browser::{Browser, catalogue::Map};
    let (mut c, g) = game(3);
    let mut browser = Browser::new(!cfg!(feature = "menu-web"));
    let mut map = Map::new("surf_test");
    map.public = true;
    browser.maps.push(map);
    c.browser = Some(Box::new(browser));
    c.board_frame(&g);
    c.run("+showscores");
    c.board_frame(&g);
    assert!(!c.board.has_ranked && !c.board.ranked());
    assert_eq!(c.board.lines.len(), 3);
    assert_eq!(c.board.kinds[3], [0.; 4]);
}
