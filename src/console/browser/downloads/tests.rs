// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::console::{
    Console,
    browser::{
        Player,
        story::{EVENTS, STORY},
    },
};
use crate::video::Event;

fn map(id: &str) -> Map {
    let row = format!("dl {id} surf m 8 23905 2026-10-11 0 0 8 - 1 1 1");
    Map {
        offer: Offer::from_row(&row.split_whitespace().collect::<Vec<_>>()),
        public: true,
        ..Map::new(id)
    }
}
fn peer(build: u8) -> Player {
    Player {
        name: "Gold".into(),
        map: "surf_anubis".into(),
        friend: false,
        avatar: None,
        route: None,
        build: [build; 32],
    }
}
fn active() -> Browser {
    let mut b = Browser::new(true);
    b.presence(Connection::Online, vec![peer(1)]);
    b.replace_maps(vec![map("surf_anubis"), map("surf_boreas")]);
    b
}
fn completed(b: &mut Browser) {
    b.download = Some(Transfer {
        intent: b.intent().unwrap(),
        launch: true,
        job: None,
        label: "Installed".into(),
        scanned: false,
    });
    b.io.scan = true;
}
#[test]
fn switching_builds_or_mode_disarms_launch_and_lobby_hashes_stay_exact() {
    let mut b = Browser::new(true);
    let mut port = peer(2);
    port.name = "Blue".into();
    port.map = "surf_anubis_css".into();
    b.presence(Connection::Online, vec![peer(1), port]);
    let mut entries = ["surf_anubis", "surf_anubis_css", "surf_anubis_css_fix"]
        .into_iter()
        .map(|id| (id.to_owned(), map(id)))
        .collect();
    super::super::catalogue::editions(&mut entries, &Default::default());
    b.replace_maps(entries.into_values().collect());
    b.go(1);
    assert_eq!(b.visible.len(), 1);
    completed(&mut b);
    b.choose_build(true);
    b.check_intent();
    assert!(!b.download.take().unwrap().launch);
    assert_eq!(b.intent().unwrap().id, "surf_anubis_css");
    completed(&mut b);
    b.input(&Event::sample(0, 2, "f1"), "f1", [0.; 2]);
    b.check_intent();
    assert!(!b.download.take().unwrap().launch);
    b.go(0);
    assert_eq!(b.visible.len(), 2);
    for i in 0..2 {
        b.select(i);
        let intent = b.intent().unwrap();
        assert_eq!(intent.id, b.players[i].map);
        assert_eq!(intent.builds, [b.players[i].build]);
    }
    b.io.remote_ready = true;
    b.maps[1].installed = true;
    assert!(b.request_hosted("surf_anubis_css"));
    b.requested_download();
    assert_eq!(b.start_map.as_deref(), Some("surf_anubis_css"));
    assert_eq!(b.selected().unwrap().id, "surf_anubis_css");
}
#[test]
fn only_live_offers_not_peers_or_local_catalogue_can_download() {
    let mut b = Browser::new(true);
    b.presence(Connection::Online, vec![peer(1)]);
    assert!(b.download_button(false).is_none());
    let mut hosted = map("surf_anubis");
    hosted.offer = None;
    b.replace_maps(vec![hosted]);
    assert!(!b.request_download(false, false));
    b.replace_maps(vec![map("surf_anubis")]);
    assert_eq!(b.download_button(false).as_deref(), Some("Get & play"));
    b.web = false;
    assert!(!b.request_download(false, false));
    b.web = true;
    b.go(1);
    b.presence(Connection::Connecting, vec![]);
    assert_eq!(b.download_button(false).as_deref(), Some("Get 24 MiB"));
    b.presence(Connection::Unavailable, vec![]);
    assert_eq!(b.download_button(true).as_deref(), Some("Get 24 MiB"));
    assert!(!b.download_hint(true).unwrap().contains("and play"));
    assert_eq!(b.download_button(false).as_deref(), Some("Get & play"));
    assert!(b.download_hint(false).unwrap().contains("and play"));
    b.maps[0].installed = true;
    assert!(b.download_button(false).is_none());
}
#[test]
fn offline_get_and_play_requires_the_same_selection_and_session_after_rescan() {
    for action in 0..5 {
        let mut b = Browser::new(true);
        b.replace_maps(vec![map("surf_anubis"), map("surf_boreas")]);
        b.go(1);
        completed(&mut b);
        match action {
            0 => (),
            1 => b.select(1),
            2 => b.presence(Connection::Online, vec![]),
            3 => b.presence(Connection::Disconnected, vec![]),
            4 => b.disarm(),
            _ => unreachable!(),
        }
        b.check_intent();
        b.select(0);
        b.presence(Connection::Unavailable, vec![]);
        b.maps[0].installed = true;
        b.io.scan = false;
        b.scanned_download(true);
        assert_eq!(b.poll_download(&mut None), action == 0, "action {action}");
        assert!(!b.poll_download(&mut None));
    }
}
#[test]
fn mission_rules_and_exact_timed_files_apply_before_download() {
    let mut b = active();
    b.go(STORY);
    b.replace_maps(vec![map("surf_demise"), map("surf_garden")]);
    assert!(b.download_button(false).is_some());
    let index = b.maps.iter().position(|m| m.id == "surf_demise").unwrap();
    b.maps[index].installed = true;
    assert_eq!(b.download_button(false).as_deref(), Some("Get timer"));
    b.maps[index].timed = vec![(0, 0)];
    assert!(b.download_button(false).is_none());
    b.mission_action(super::super::story::Action::Chapter(true), 1);
    assert!(b.download_button(false).is_none());
    b.go(EVENTS);
    b.mission_action(super::super::story::Action::Level(1), 1);
    assert!(b.download_button(false).is_some());
    completed(&mut b);
    b.story.at += 8 * 86400;
    b.check_intent();
    assert!(b.download_button(false).is_none());
    assert!(!b.download.unwrap().launch);
}
#[test]
fn rescan_stale_selection_disconnect_and_changed_build_cannot_force_travel() {
    for action in 0..7 {
        let mut b = active();
        b.target = Some("Gold".into());
        completed(&mut b);
        assert_eq!(b.download.as_ref().unwrap().intent.builds, vec![[1; 32]]);
        // Reply to the disk scan that began before publish.
        b.scanned_download(true);
        assert!(!b.poll_download(&mut None));
        match action {
            0 => (),
            1 => b.presence(Connection::Online, vec![peer(2)]),
            2 => b.presence(Connection::Disconnected, vec![]),
            3 => b.go(1),
            4 => {
                b.cancel_download();
            }
            5 => b.presence(Connection::Online, vec![]),
            6 => b.disarm(),
            _ => unreachable!(),
        }
        b.maps[0].installed = true;
        b.io.scan = false;
        b.scanned_download(true);
        assert_eq!(b.poll_download(&mut None), action == 0, "action {action}");
        assert!(!b.poll_download(&mut None), "one launch only");
    }
}

#[test]
fn direct_requests_need_admission_live_catalogue_and_exact_id() {
    let mut b = Browser::new(false);
    assert!(!b.request_hosted("surf_a"));
    b.web = true;
    assert!(!b.request_hosted("../surf_a"));
    assert!(b.request_hosted("SURF_A.bsp"));
    b.status = Connection::Connecting;
    b.requested_download();
    assert_eq!(b.requested.as_deref(), Some("surf_a"));
    b.status = Connection::Online;
    b.requested_download();
    assert!(b.requested.is_some());
    b.replace_maps(vec![map("surf_anubis")]);
    b.io.remote_ready = true;
    b.requested_download();
    assert!(b.requested.is_none() && b.download.is_none());
    assert!(b.note.contains("not available"));
    assert!(b.request_hosted("surf_anubis"));
    b.maps[0].installed = true;
    b.requested_download();
    assert_eq!(b.start_map.as_deref(), Some("surf_anubis"));
    assert!(b.download.is_none());
}

// Run in a fresh process, so other tests and the caller's map installation
// cannot be affected by the game's working-directory convention.
#[test]
#[ignore = "live web: download a real hosted course through the native browser"]
fn live_get_and_play() {
    use std::{
        fs,
        process::Command,
        time::{Duration, Instant},
    };
    let test = "console::browser::downloads::tests::live_get_and_play";
    if std::env::var_os("WOS_MAP_BROWSER_CHILD").is_none() {
        let root = std::env::temp_dir().join(format!("wos-install-browser-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("maps")).unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .args([test, "--exact", "--ignored", "--nocapture"])
            .current_dir(&root)
            .env("WOS_MAP_BROWSER_CHILD", "1")
            .status();
        fs::remove_dir_all(&root).unwrap();
        assert!(result.unwrap().success());
        return;
    }
    assert!(fs::read_dir("maps").unwrap().next().is_none());
    let direct = std::env::var_os("WOS_MAP_TEST_DIRECT").is_some();
    let mut c = Console::new("", false);
    c.picker.open = true;
    c.picker.launch = true;
    let mut b = Browser::new(true);
    b.status = Connection::Online;
    if direct {
        assert!(b.request_hosted("surf_anubis"));
    } else {
        b.go(1);
    }
    c.browser = Some(Box::new(b));
    let start = Instant::now();
    let mut pressed = false;
    while c.picker.open {
        c.browser_frame();
        let b = c.browser.as_mut().unwrap();
        if direct {
            if c.picker.open && b.requested.is_none() && b.download.is_none() {
                panic!("No direct travel: {}", b.note);
            }
        } else if !pressed
            && let Some(i) = b
                .visible
                .iter()
                .position(|&i| b.maps[i].id == "surf_anubis" && b.maps[i].offer.is_some())
        {
            b.select(i);
            assert_eq!(b.download_button(false).as_deref(), Some("Get & play"));
            c.browser_event(&Event::sample(0, 2, "return"), "return");
            assert!(c.actions.is_empty());
            pressed = true;
        } else if pressed && c.picker.open && b.download.is_none() {
            panic!("No travel: {}", b.note);
        }
        assert!(start.elapsed() < Duration::from_secs(120));
        std::thread::sleep(Duration::from_millis(16));
    }
    assert_eq!(c.actions.pop_front().as_deref(), Some("map surf_anubis"));
    let m = c.browser.as_ref().unwrap().selected().unwrap();
    assert!(m.installed && m.timed.contains(&(0, 0)));
    assert!(c.browser.as_ref().unwrap().download_button(false).is_none());
}
