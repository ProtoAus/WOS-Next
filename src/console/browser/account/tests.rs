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

#[test]
fn only_an_expired_interactive_code_can_offer_a_new_code_directly() {
    for result in [
        "expired",
        "taken",
        "setup",
        "revoked",
        "refused",
        "busy",
        "unavailable",
        "failed",
    ] {
        let mut a = Account::default();
        a.line(result);
        assert!(!a.can_link());
        let mut a = Account::default();
        a.remember = true;
        a.line("pin 00112233");
        let [x, y, w, h] = a.panel([720., 480.]).controls[COPY_CODE].unwrap();
        let point = [x + w * 0.5, y + h * 0.5];
        assert_eq!(a.panel([720., 480.]).hit(point), Some(COPY_CODE));
        a.line(result);
        assert_eq!(a.panel([720., 480.]).hit(point), None);
        assert!(a.pin.is_none());
        assert_eq!(a.can_link(), result == "expired");
        assert_eq!(
            a.panel([720., 480.]).controls[0].is_some(),
            result == "expired"
        );
        a.line("pin 33445566");
        assert!(a.pin.is_none());
    }
}

#[test]
fn hiding_and_reopening_the_code_keeps_one_request_and_clears_on_disconnect() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(false);
    b.go(ACCOUNT);
    b.account.enabled = true;
    b.account.remember = true;
    let (tx, rx) = mpsc::sync_channel(2);
    b.account.worker = Some(rx);
    b.account.expires = Some(Instant::now() + Duration::from_secs(60));
    let [x, y, w, h] = b.records_button();
    let mut click = Event::sample(0, 6, "");
    click.key = 1;
    click.x = x + w / 2.;
    click.y = y + h / 2.;
    c.browser = Some(Box::new(b));
    assert!(c.account_input(&click, ""));
    tx.send("pin 01234567".into()).unwrap();
    c.account_frame();
    let f11 = Event::sample(0, 2, "f11");
    assert!(c.account_input(&f11, "f11"));
    assert!(!c.browser.as_ref().unwrap().account.open);
    assert!(c.account_input(&f11, "f11"));
    let b = c.browser.as_ref().unwrap();
    assert_eq!(b.account.pin.as_deref(), Some("01234567"));
    assert!(b.records_panel().controls[..3].iter().all(Option::is_none));
    drop(tx);
    c.account_frame();
    let a = &c.browser.as_ref().unwrap().account;
    assert!(a.pin.is_none() && !a.can_link());
    assert!(matches!(a.sign_in, SignIn::Problem(..)));
}

#[test]
fn existing_steam_link_offers_progress_only_with_an_empty_bookmark() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(false);
    b.account.open = true;
    b.account.enabled = true;
    b.account.line("linked 001122334455");
    b.account.line("done");
    assert!(b.records_panel().controls[2].is_none());
    b.story.allow_public = true;
    b.story.public.set("aabbccddeeff");
    assert!(b.records_panel().controls[2].is_none());
    b.story.public.set("");
    let [x, y, w, h] = b.records_panel().controls[2].unwrap();
    c.browser = Some(Box::new(b));
    let mut click = Event::sample(0, 6, "");
    click.key = 1;
    click.x = x + w / 2.;
    click.y = y + h / 2.;
    assert!(c.account_input(&click, ""));
    let b = c.browser.as_ref().unwrap();
    assert_eq!(b.page, ACCOUNT);
    assert_eq!(b.story.public.profile, "001122334455");
    assert!(!b.account.open && c.actions.is_empty());
}

#[test]
#[ignore = "private SDL/Vulkan display and clipboard, synthetic accounts, writes to owned TMPDIR"]
fn steam_flow_pixels() {
    use crate::{
        play::Game,
        scene::Scene,
        telemetry::Telemetry,
        ui::Ui,
        video::{Video, View},
    };
    let mut scene = Scene::menu();
    let mut gpu = Video::new(&mut scene, false, 1, false, false, 0, false).unwrap();
    let mut ui = Ui::new(std::mem::take(&mut gpu.glyphs));
    let mut c = Console::new("", false);
    let g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    let stats = Telemetry::default();
    let view = View {
        fov: 90.,
        ..Default::default()
    };
    c.picker.open = true;
    for size in [gpu.canvas(), [720., 480.]] {
        ui.resize(size);
        c.resize(size);
        for state in [
            "account", "unlinked", "pin", "copied", "expired", "setup", "taken", "refused",
            "linked", "profile",
        ] {
            let mut b = Browser::new(false);
            b.resize(size);
            b.story.allow_public = true;
            b.go(ACCOUNT);
            let a = &mut b.account;
            a.enabled = true;
            a.open = !matches!(state, "account" | "profile");
            match state {
                "account" => (),
                "pin" | "copied" | "expired" | "refused" => {
                    a.remember = true;
                    a.line("pin 01234567");
                    if matches!(state, "pin" | "copied") {
                        a.worker = Some(mpsc::sync_channel(1).1);
                    } else {
                        a.line(state);
                    }
                }
                "linked" | "profile" => {
                    a.line("linked abcdef012345");
                    a.multiplayer = "Rider".into();
                    b.room_name = Some("Rider-abcde".into());
                    b.linked_lobby = true;
                    a.line("row next surf_example 0 1 9845 3 clean");
                    a.line("row ranked surf_example 0 0 52300 2 clean");
                    a.line("done");
                    if state == "profile" {
                        b.story.public.set("abcdef012345");
                        b.story.public.books[0].player = "Rider".into();
                    }
                    #[cfg(feature = "rooms")]
                    {
                        let image: Vec<u8> = (0..64 * 64)
                            .flat_map(|i| {
                                if i % 64 > i / 64 {
                                    [38, 221, 175, 255]
                                } else {
                                    [91, 48, 215, 255]
                                }
                            })
                            .collect();
                        b.fixture_portrait("abcdef012345".into(), &image);
                    }
                }
                other => a.line(other),
            }
            b.revision = c.browser.as_ref().map_or(1, |old| old.revision + 1);
            c.browser = Some(Box::new(b));
            if state == "copied" {
                let panel = c.browser.as_ref().unwrap().records_panel();
                let [x, y, w, h] = panel.controls[COPY_CODE].unwrap();
                let mut click = Event::sample(0, 6, "");
                click.key = 1;
                click.x = x + w * 0.5;
                click.y = y + h * 0.5;
                let mut shortcut = Event::sample(0, 2, "C");
                shortcut.ctrl = 1;
                for event in [&click, &shortcut] {
                    assert!(crate::video::copy("untouched"));
                    c.event(event);
                    assert_eq!(crate::video::paste(), "01234567");
                    assert_eq!(
                        c.browser.as_ref().unwrap().account.copy_caption(),
                        "Copied!"
                    );
                }
                assert!(c.actions.is_empty());
            }
            let file = std::env::temp_dir().join(format!("steam-{}-{state}.png", size[0]));
            assert!(!file.exists());
            assert!((0..10).any(|_| {
                ui.verts.clear();
                ui.foreground(&c, &g, 0., &stats);
                #[cfg(feature = "rooms")]
                assert_eq!(
                    ui.verts.iter().any(|q| q[12] == 4. && q[13] == 255.),
                    matches!(state, "linked" | "profile")
                );
                gpu.render(
                    &Default::default(),
                    &mut scene,
                    &view,
                    &ui.verts,
                    file.to_str(),
                    None,
                )
                .unwrap()
            }));
            if state == "copied" {
                let a = &mut c.browser.as_mut().unwrap().account;
                assert!(a.animate(size, Instant::now() + Duration::from_secs(3)));
                assert_eq!(a.copy_caption(), "Copy code");
                a.line("expired");
                assert!(crate::video::copy("untouched"));
                let mut shortcut = Event::sample(0, 2, "C");
                shortcut.ctrl = 1;
                c.event(&shortcut);
                assert_eq!(crate::video::paste(), "untouched");
            }
        }
    }
}
