// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::console::browser::Browser;

#[test]
fn separate_placements_for_local_layouts() {
    let mut a = Account::default();
    a.line("linked 0123abcd4567");
    a.line("row local example 2 0 1230 3 clean");
    a.line("row next example 0 2 1230 1 saves");
    a.line("done");
    assert_eq!(a.rows.len(), 2);
    assert_eq!(a.rows[0].source, "Next local");
    assert_eq!(a.rows[1].source, "Next");
}

#[test]
fn personal_scroll_is_smooth_clamped_and_drag_matches_thumb() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(false);
    b.account.open = true;
    b.account.line("linked 0123abcd4567");
    for _ in 0..2620 {
        b.account.line("row next surf_a 0 1 135 1 saves");
    }
    b.account.line("done");
    b.resize([1280., 800.]);
    let size = b.layout.screen;
    let panel = b.account.panel(size);
    let mut wheel = Event::sample(1, 8, "");
    wheel.dy = -1.;
    c.browser = Some(Box::new(b));
    assert!(c.account_input(&wheel, ""));
    let a = &mut c.browser.as_mut().unwrap().account;
    assert_eq!(a.scroll.position, 0.);
    a.animate(size, Instant::now() + Duration::from_secs(1));
    assert_eq!(a.scroll.position, 3.);
    let [x, y, w, h] = panel.track();
    let mut drag = Event::sample(1, 6, "");
    drag.key = 1;
    drag.x = x + w * 0.5;
    drag.y = y + h - 1.;
    let rev = c.browser.as_ref().unwrap().revision;
    c.account_input(&drag, "");
    let b = c.browser.as_ref().unwrap();
    assert_ne!(b.revision, rev);
    assert_eq!(b.account.scroll.first(), 2620 - panel.rows);
    let (top, height) = panel.thumb(&b.account);
    assert!((top + height - y - h).abs() < 0.01);
    drag.kind = 7;
    drag.y = y;
    c.account_input(&drag, "");
    let a = &c.browser.as_ref().unwrap().account;
    assert_eq!(a.scroll.position, 0.);
    assert!(a.drag.is_none());
    for screen in [[720., 480.], [1280., 800.], [3840., 2160.]] {
        let panel = a.panel(screen);
        for (i, &rect) in panel.controls.iter().enumerate() {
            if let Some([x, y, w, h]) = rect {
                assert_eq!(panel.hit([x + w / 2., y + h / 2.]), Some(i));
            }
        }
    }
}
#[test]
fn only_a_link_result_can_set_the_public_bookmark() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(false);
    let (tx, rx) = mpsc::sync_channel(10);
    b.account.worker = Some(rx);
    b.account.expires = Some(Instant::now() + Duration::from_secs(60));
    b.account.remember = true;
    b.account.open = true;
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    for text in [
        "pin 00301009",
        "linked 76561789000012345",
        "linked 001100229933;quit",
        "row next surf_a 0 1 100 1 saves",
    ] {
        tx.send(text.into()).unwrap();
    }
    c.account_frame();
    let b = c.browser.as_ref().unwrap();
    assert!(b.story.public.profile.is_empty() && b.account.rows.is_empty());
    for text in [
        "linked 0123abcd4567",
        "row next surf_a 0 1 135 1 saves",
        "row ranked surf_b 1 2 999 9 normal",
        "row next surf_a;quit 0 1 100 1 saves",
        "row next surf_a 0 1 0 1 clean",
        "done",
    ] {
        tx.send(text.into()).unwrap();
    }
    drop(tx);
    c.account_frame();
    let b = c.browser.as_ref().unwrap();
    assert_eq!(b.story.public.profile, "0123abcd4567");
    assert!(b.account.refresh_seat);
    assert!(b.account.panel([1280., 800.]).controls[2].is_none());
    assert_eq!(b.account.rows.len(), 2);
    assert_eq!(b.account.rows[0].ms, 135);
    assert_eq!(b.account.rows[0].route, "Stage 1 / saves");
    assert_eq!(b.account.rows[1].place, 9);
    assert_eq!(b.account.rows[1].route, "B1.2 / normal");
    assert!(b.account.pin.is_none());
    assert!(!b.account.busy());
    assert!(c.actions.is_empty() && c.dirty);
}

#[test]
fn panel_is_explicit_and_cannot_run_commands_or_leak_a_pin_on_error() {
    let mut c = Console::new("", false);
    c.browser = Some(Box::new(Browser::new(false)));
    c.picker.open = true;
    let key = |name: &str| Event::sample(1, 2, name);
    assert!(!c.account_input(&key("f11"), "f11"));
    let b = c.browser.as_mut().unwrap();
    b.account.enabled = true;
    b.account.remember = true;
    let (tx, rx) = mpsc::sync_channel(2);
    b.account.worker = Some(rx);
    b.account.expires = Some(Instant::now() + Duration::from_secs(60));
    assert!(c.account_input(&key("f11"), "f11"));
    tx.send("pin 00123456".into()).unwrap();
    c.account_frame();
    let b = c.browser.as_ref().unwrap();
    assert!(b.account.open);
    assert_eq!(b.account.pin.as_deref(), Some("00123456"));
    assert!(c.account_input(&key("return"), "return"));
    tx.send("expired".into()).unwrap();
    drop(tx);
    c.account_frame();
    assert!(c.browser.as_ref().unwrap().account.pin.is_none());
    assert!(c.account_input(&key("escape"), "escape"));
    assert!(!c.browser.as_ref().unwrap().account.open);
    assert!(c.actions.is_empty());
}

#[test]
fn only_queue_placement_updates_for_an_open_personal_view() {
    let mut c = Console::new("surf_example", false);
    c.browser = Some(Box::new(super::super::Browser::new(false)));
    c.browser.as_mut().unwrap().account.enabled = true;
    c.placement_changed();
    assert!(c.browser.as_ref().unwrap().account.refresh_after.is_none());
    c.browser.as_mut().unwrap().account.open = true;
    c.placement_changed();
    let b = c.browser.as_ref().unwrap();
    assert!(b.account.refresh_after.is_some());
    assert!(!b.account.busy());
}

#[test]
fn guest_or_profile_data_alone_never_enables_a_new_link() {
    let mut a = Account::default();
    a.line("pin 12345678");
    a.line("linked 0123456789ab");
    assert!(!a.can_link() && a.pin.is_none());
    a.line("taken");
    assert!(!a.can_link());
    a.line("unlinked");
    assert!(!a.can_link());
    let mut fresh = Account::default();
    fresh.line("unlinked");
    assert!(fresh.can_link());
}
