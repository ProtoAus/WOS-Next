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
        timer_only: b.download_map().unwrap().installed,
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
    // Playing alone never waits for the lobby. A lobby of others does.
    b.presence(Connection::Connecting, vec![]);
    assert_eq!(b.download_button(false).as_deref(), Some("Get & play"));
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
fn empty_lobby_download_rechecks_the_builds_before_travel() {
    let mut b = Browser::new(true);
    b.presence(Connection::Online, vec![]);
    let mut m = map("surf_anubis");
    m.tier = 1;
    b.replace_maps(vec![m]);
    assert!(b.intent().unwrap().builds.is_empty());
    completed(&mut b);
    b.presence(Connection::Online, vec![peer(2)]);
    b.check_intent();
    assert!(!b.download.unwrap().launch);
}
#[test]
fn mission_rules_and_exact_timed_files_apply_before_download() {
    let mut b = active();
    super::super::story::tests::published(&mut b);
    b.go(STORY);
    b.replace_maps(vec![map("surf_demise"), map("surf_garden")]);
    assert!(b.download_button(false).is_some());
    let index = b.maps.iter().position(|m| m.id == "surf_demise").unwrap();
    b.maps[index].installed = true;
    b.maps[index].missing_zone = true;
    assert_eq!(b.download_button(false).as_deref(), Some("Timer & play"));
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
    let local = std::env::var_os("WOS_MAP_TEST_BHOP").is_some();
    let null = std::env::var_os("WOS_MAP_TEST_NULL").is_some();
    let target = if null {
        "surf_null"
    } else if local {
        "bhop_2006isback"
    } else {
        "surf_anubis"
    };
    let mut c = Console::new("", false);
    c.picker.open = true;
    c.picker.launch = true;
    let mut b = Browser::new(true);
    if direct {
        b.status = Connection::Online;
        assert!(b.request_hosted(target));
    } else {
        b.start_maps();
        if local {
            b.mode = super::super::catalogue::Mode::Bhop;
        }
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
                .position(|&i| b.maps[i].id == target && b.maps[i].offer.is_some())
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
    assert_eq!(c.actions.pop_front(), Some(format!("map {target}")));
    let m = c.browser.as_ref().unwrap().selected().unwrap();
    assert!(m.installed && m.timed.contains(&(0, 0)));
    assert_eq!(m.local_timer, local || null);
    if null {
        use crate::transition::Mode;
        assert!(crate::course::Course::load(std::path::Path::new("maps"), target).is_err());
        assert_eq!(
            Mode::select(target, false, true).unwrap().for_play(target),
            Mode::Surf
        );
    }
    assert!(c.browser.as_ref().unwrap().download_button(false).is_none());
}

#[test]
#[ignore = "set WOS_MAPDL_FIXTURE to a public MAPDL v1 export; no network"]
fn every_enabled_build_is_selectable_by_exact_name() {
    let path = std::env::var_os("WOS_MAPDL_FIXTURE").unwrap();
    let raw = std::fs::read(path).unwrap();
    let mut b = Browser::new(true);
    b.start_maps();
    b.replace_maps(super::super::catalogue::load(Some(&raw)).unwrap());
    let mut found = 0;
    for line in std::str::from_utf8(&raw).unwrap().lines().skip(1) {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        if fields.first() != Some(&"dl") || fields.len() < 14 || fields[12..14] != ["1", "1"] {
            continue;
        }
        b.mode = match fields[2] {
            "surf" => super::super::catalogue::Mode::Surf,
            "bhop" => super::super::catalogue::Mode::Bhop,
            _ => continue,
        };
        b.query = fields[1].to_ascii_lowercase();
        b.refilter();
        let i = b
            .visible
            .iter()
            .position(|&i| b.maps[i].id == b.query)
            .unwrap_or_else(|| panic!("Unlisted build {}", b.query));
        b.select(i);
        let selected = b.selected().unwrap();
        assert!(selected.offer.is_some(), "No offer for {}", b.query);
        if !selected.installed {
            assert!(b.downloadable().is_some(), "{}", b.query);
        }
        found += 1;
    }
    assert!(found > 0);
    eprintln!("Checked {found} enabled builds");
}

#[test]
fn installed_missing_timer_is_explicit_and_failure_restores_play() {
    let mut b = Browser::new(true);
    let mut m = map("surf_sample");
    m.installed = true;
    m.missing_zone = true;
    b.replace_maps(vec![m]);
    b.go(1);
    assert_eq!(b.download_button(false).as_deref(), Some("Timer & play"));
    assert!(b.download_hint(false).unwrap().contains("Download timer"));
    assert!(b.download.is_none());
    b.web = false;
    assert!(b.download_button(false).is_none());
    b.web = true;
    b.download_failed(&b.intent().unwrap(), "Timer unavailable");
    assert!(b.note.contains("F5"));
    assert!(b.download_button(false).is_none());
    assert!(!b.request_download(false, false));
    assert!(b.selected().unwrap().installed);
    b.maps[0].missing_zone = true;
    completed(&mut b);
    b.maps[0].missing_zone = false;
    b.io.scan = false;
    b.scanned_download(true);
    assert!(b.poll_download(&mut None));
    assert!(!b.poll_download(&mut None));
}
#[test]
fn downloadable_variant_beats_disabled_default_but_not_installed_or_explicit() {
    let mut b = Browser::new(true);
    let mut base = map("surf_sample");
    base.offer = None;
    let mut entries = [base, map("surf_sample_css")]
        .into_iter()
        .map(|m| (m.id.clone(), m))
        .collect();
    super::super::catalogue::editions(&mut entries, &Default::default());
    b.replace_maps(entries.into_values().collect());
    b.go(1);
    assert_eq!(b.selected().unwrap().id, "surf_sample_css");
    assert!(b.download_hint(false).unwrap().contains("+ timer"));
    b.maps[0].installed = true;
    assert_eq!(b.listed_build(0), Some(0));
    b.query = "surf_sample_css".into();
    assert_eq!(b.listed_build(0), Some(1));
}
#[test]
fn fresh_install_without_a_gateway_timer_launches_once_and_does_not_repair_loop() {
    let mut b = Browser::new(true);
    b.replace_maps(vec![map("surf_sample")]);
    b.go(1);
    completed(&mut b);
    b.maps[0].installed = true;
    b.maps[0].missing_zone = true;
    b.io.scan = false;
    b.scanned_download(true);
    assert!(b.poll_download(&mut None));
    assert!(!b.poll_download(&mut None));
    assert!(b.download_button(false).is_none());
    assert!(!b.request_download(true, false));
    assert!(b.note.contains("Timer unavailable"));
}

#[cfg(feature = "rooms")]
#[test]
fn arena_download_pins_the_build_and_never_follows_a_mode_switch() {
    use surf_rooms::arena::{BUILD, MAP, Mode};
    let mut b = Browser::new(true);
    b.arena_available = [true; 2];
    b.presence(
        Connection::Online,
        vec![Player {
            map: MAP.into(),
            ..peer(9)
        }],
    );
    b.replace_maps(vec![map(MAP)]);
    b.select_arena(Mode::Battle);
    assert_eq!(b.intent().unwrap().builds, [BUILD]);
    completed(&mut b);
    b.select_arena(Mode::Bomb);
    b.check_intent();
    assert!(!b.download.take().unwrap().launch);
    completed(&mut b);
    b.maps[0].installed = true;
    b.io.scan = false;
    b.scanned_download(true);
    assert!(b.poll_download(&mut None));
    assert_eq!(b.arena_selection(), Some(Mode::Bomb));
    assert_eq!(b.arena_join, None);
}
