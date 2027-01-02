// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn catalogue() -> Browser {
    let mut b = Browser::new(false);
    let maps = (0..100)
        .map(|i| Map {
            public: i != 7,
            installed: i < 90,
            tier: (i % 11) as u8,
            stages: Some(if i == 7 { 150 } else { 5 }),
            bonuses: Some(3),
            ..Map::new(&format!("surf_{i:03}"))
        })
        .collect();
    b.replace_maps(maps);
    b
}
fn select_id(b: &mut Browser, id: usize) {
    b.select(b.visible.iter().position(|&i| i == id).unwrap());
}
fn rider(name: &str, map: &str) -> Player {
    Player {
        name: name.into(),
        map: map.into(),
        route: Some((0, 3)),
        avatar: None,
        friend: name == "Mint",
        build: [1; 32],
    }
}
#[test]
fn display_alias_never_replaces_a_target_or_guesses_a_portrait() {
    let mut b = catalogue();
    let raw = "Blue-abc12";
    b.players.push(rider(raw, "surf_001"));
    assert_eq!(b.display_name(raw), raw);
    b.short_names = true;
    b.room_name = Some(raw.into());
    b.room_handle = Some("abc123456789".into());
    assert_eq!(b.display_name(raw), "Blue");
    assert_eq!(b.room_avatar(raw), b.room_handle.as_ref());
    assert_eq!(b.room_avatar("Other-abc12"), None);
    b.room_handle = Some("111111111111".into());
    assert_eq!(b.room_avatar(raw), None);
    for ordinary in [
        "Jack-Jill",
        "Pilot-42",
        "Team-ABC12",
        "Guest-123456",
        "Guest-1aa60",
    ] {
        assert_eq!(b.display_name(ordinary), ordinary);
    }
    b.players.push(rider("blue-f0134", "surf_002"));
    assert_eq!(b.display_name(raw), raw);
    assert_eq!(b.display_name("blue-f0134"), "blue-f0134");
    assert_eq!(b.players[0].name, raw);
}
fn middle([x, y, w, h]: Rect) -> [f32; 2] {
    [x + w * 0.5, y + h * 0.5]
}
fn editions(mom: bool, css: bool) -> Vec<Map> {
    let mut entries = [
        Map {
            installed: true,
            ..Map::new("surf_abc")
        },
        Map {
            public: true,
            installed: mom,
            tier: 1,
            stages: Some(5),
            momentum: true,
            ..Map::new("surf_boreas")
        },
        Map {
            public: true,
            installed: css,
            tier: 3,
            stages: Some(1),
            css: true,
            ..Map::new("surf_boreas_css")
        },
    ]
    .into_iter()
    .map(|m| (m.id.clone(), m))
    .collect();
    catalogue::editions(&mut entries, &Default::default());
    entries.into_values().collect()
}

fn click_filter(b: &mut Browser, r: Rect) {
    let mut event = Event::sample(0, 6, "");
    event.key = 1;
    event.clicks = 1;
    [event.x, event.y] = middle(r);
    assert_eq!(b.input(&event, "", [0.; 2]), Hit::None);
}

#[test]
fn maps_mode_buttons_and_f1_never_leave_a_hidden_selection() {
    let mut b = Browser::new(false);
    let f1 = Event::sample(0, 2, "f1");
    b.replace_maps(
        [
            "Bhop_Under",
            "bhoppy",
            "de_other",
            "surf_",
            "Surf_One",
            "surfer",
        ]
        .into_iter()
        .map(|name| Map {
            installed: true,
            public: true,
            stages: Some(2),
            ..Map::new(name)
        })
        .collect(),
    );
    b.presence(
        Connection::Online,
        vec![rider("Sky", "bhop_under"), rider("Blue", "de_other")],
    );
    b.input(&f1, "f1", [0.; 2]);
    assert_eq!(b.visible, [0, 2]);
    b.go(1);
    assert_eq!(b.visible, [4]);
    for screen in [[720., 480.], [1060., 720.], [1920., 1080.], [3840., 2160.]] {
        b.resize(screen);
        let l = b.layout;
        assert_eq!(b.hit(middle(l.map_search())), Hit::Search);
        assert_eq!(b.hit(middle(l.installed)), Hit::Installed);
        for mode in [Mode::Surf, Mode::Bhop] {
            assert_eq!(b.hit(middle(l.mode(mode))), Hit::Mode(mode));
            assert!(l.mode(mode)[2] >= 40.);
        }
        b.change_route(2);
        click_filter(&mut b, l.mode(Mode::Bhop));
        assert_eq!(b.visible, [0]);
        assert_eq!(b.key.as_ref().unwrap().map, "bhop_under");
        assert_eq!(b.route, (0, 0));
        b.input(&f1, "f1", [0.; 2]);
        assert_eq!(b.visible, [4]);
    }
    b.text("one", false, false);
    b.input(&f1, "f1", [0.; 2]);
    assert_eq!(b.mode, Mode::Bhop);
    assert!(b.selected().is_none() && b.key.is_none() && b.background().is_none());
    let mut c = Console::new("", false);
    c.picker.open = true;
    c.browser = Some(Box::new(b));
    c.browser_event(&Event::sample(0, 2, "return"), "return");
    assert!(c.actions.is_empty());
    let b = c.browser.as_mut().unwrap();
    b.act(Hit::Person(1), 1);
    assert_eq!(b.selected().unwrap().id, "de_other");
    b.go(1);
    assert!(b.selected().is_none());
    b.text("", true, true);
    assert_eq!(b.selected().unwrap().name, "Bhop_Under");
    b.act(Hit::Lookup, 1);
    b.input(&f1, "f1", [0.; 2]);
    assert_eq!(b.mode, Mode::Bhop);
}

#[test]
fn multi_build_search_and_controls_visit_each_exact_eligible_id() {
    let mut b = Browser::new(false);
    let ids = [
        "surf_base",
        "surf_base_css",
        "surf_base_css_fix",
        "surf_base_remix",
        "surf_port",
    ];
    let mut entries = ids
        .iter()
        .map(|id| {
            let map = Map {
                public: true,
                installed: *id != "surf_base_css_fix",
                ..Map::new(id)
            };
            (map.id.clone(), map)
        })
        .collect();
    catalogue::editions(
        &mut entries,
        &[("surf_port".into(), "surf_base".into())].into(),
    );
    b.replace_maps(entries.into_values().collect());
    b.go(1);
    assert_eq!(b.visible.len(), 1);
    for id in ids {
        assert_eq!(b.selected().unwrap().id, id);
        assert_eq!(b.key.as_ref().unwrap().map, id);
        let next = b.layout.edition(true);
        click_filter(&mut b, next);
    }
    assert_eq!(b.selected().unwrap().id, "surf_base");
    b.text("SURF_PORT", false, false);
    assert_eq!(b.selected().unwrap().id, "surf_port");
    let mut key = Event::sample(0, 2, "left");
    key.ctrl = 1;
    b.input(&key, "left", [0.; 2]);
    assert_eq!(b.selected().unwrap().id, "surf_base_remix");
    assert!(b.query.is_empty());
    b.act(Hit::Installed, 1);
    b.input(&key, "left", [0.; 2]);
    assert_eq!(b.selected().unwrap().id, "surf_base_css");
    b.act(Hit::Installed, 1);
    b.input(&key, "right", [0.; 2]);
    assert_eq!(b.selected().unwrap().id, "surf_base_css_fix");
    b.text("surf_base_css", false, false);
    assert_eq!(b.selected().unwrap().id, "surf_base_css");
    b.text("", true, true);
    assert_eq!(b.selected().unwrap().id, "surf_base_css_fix");
    b.presence(Connection::Online, vec![rider("Other", "a_private")]);
    b.input(&key, "right", [0.; 2]);
    assert_eq!(b.selected().unwrap().id, "surf_base_remix");
}

#[test]
fn editions_switch_the_real_load_board_and_route_but_not_the_lobby() {
    let mut b = Browser::new(false);
    b.replace_maps(editions(true, true));
    b.go(1);
    assert_eq!(b.visible, [1, 0]);
    select_id(&mut b, 1);
    assert_eq!(b.build_switch().unwrap().index, 0);
    b.change_route(4);
    b.offset = 50;
    b.board_first = 3;
    for screen in [
        [720., 480.],
        [1024., 768.],
        [1280., 800.],
        [1920., 1200.],
        [3840., 2160.],
    ] {
        b.resize(screen);
        let l = b.layout;
        let inset = (10. * l.scale).round();
        for button in [l.play, l.roster, l.edition(false), l.edition(true)] {
            assert_eq!(l.banner[1] + l.banner[3] - button[1] - button[3], inset);
        }
        assert_eq!(b.hit(middle(l.play)), Hit::Load);
        for next in [false, true] {
            let r = l.edition(next);
            assert!(
                r[0] >= b.layout.play[0] + b.layout.play[2]
                    && r[0] + r[2] <= b.layout.roster[0]
                    && r[2] >= 30.,
                "{screen:?}: {r:?}"
            );
            assert_eq!(b.hit(middle(r)), Hit::Edition(next));
        }
    }
    b.act(Hit::Edition(true), 1);
    assert_eq!(b.visible, [2, 0]);
    assert_eq!(b.key.as_ref().unwrap().map, "surf_boreas_css");
    assert_eq!(b.routes, [(0, 0), (0, 1)]);
    assert_eq!((b.route, b.offset, b.board_first), ((0, 0), 0, 0));
    b.act(Hit::Source, 1);
    assert_eq!(b.build_switch().unwrap().index, 1);
    b.replace_maps(editions(true, true));
    assert_eq!(b.build_switch().unwrap().index, 1);
    b.presence(
        Connection::Online,
        vec![
            rider("Mint", "surf_boreas"),
            rider("Blue", "surf_boreas_css"),
            rider("Extra", "a_private"),
        ],
    );
    assert_eq!(
        b.playing(b.selected().unwrap()).next().unwrap().name,
        "Blue"
    );
    b.act(Hit::Person(0), 1);
    assert_eq!(b.visible.len(), 3);
    assert!(b.build_switch().is_none());
    assert_eq!(b.selected().unwrap().id, "surf_boreas");
    b.go(1);
    assert_eq!(b.selected().unwrap().id, "surf_boreas_css");
    let mut c = Console::new("", false);
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    c.browser_event(&Event::sample(0, 2, "return"), "return");
    assert_eq!(
        c.actions.pop_front().as_deref(),
        Some("map surf_boreas_css")
    );
}
#[test]
fn editions_fallback_only_while_required() {
    let mut b = Browser::new(false);
    b.replace_maps(editions(false, true));
    b.go(1);
    select_id(&mut b, 2);
    assert_eq!(b.build_switch().unwrap().index, 1);
    b.replace_maps(editions(true, true));
    assert_eq!(b.build_switch().unwrap().index, 0);
    b.text("BOREAS_CSS", false, false);
    assert_eq!(b.build_switch().unwrap().index, 1);
    b.text("", true, true);
    assert_eq!(b.build_switch().unwrap().index, 0);
    b.act(Hit::Tier(3), 1);
    assert_eq!(b.build_switch().unwrap().index, 1);
    b.act(Hit::Edition(false), 1);
    assert_eq!(b.build_switch().unwrap().index, 1);
    b.act(Hit::Tier(0), 1);
    assert_eq!(b.build_switch().unwrap().index, 0);
    b.act(Hit::Edition(true), 1);
    b.classes = 1;
    b.refilter();
    assert_eq!(b.build_switch().unwrap().index, 0);
    b.classes = 0;
    b.refilter();
    assert_eq!(b.build_switch().unwrap().index, 1);
    b.replace_maps(editions(true, false));
    b.act(Hit::Installed, 1);
    assert_eq!(b.build_switch().unwrap().index, 0);
    b.act(Hit::Installed, 1);
    assert_eq!(b.build_switch().unwrap().index, 1);
    let mut e = Event::sample(0, 2, "left");
    e.ctrl = 1;
    b.input(&e, "left", [0.; 2]);
    assert_eq!(b.build_switch().unwrap().index, 0);
}

#[test]
#[cfg(feature = "menu-web")]
#[ignore = "opt-in anonymous public catalogue and local maps"]
fn editions_live_catalogue() {
    let data = crate::menu_web::catalogue().unwrap();
    for remote in [None, Some(data.as_slice())] {
        let mut b = Browser::new(false);
        b.replace_maps(super::catalogue::load(remote).unwrap());
        b.go(1);
        let surf = b.maps.iter().filter(|m| m.mode == Some(Mode::Surf));
        let pairs = surf.clone().filter(|m| m.family() != m.id).count();
        eprintln!(
            "remote={} maps={} pairs={pairs} rows={}",
            remote.is_some(),
            b.maps.len(),
            b.visible.len()
        );
        assert_eq!(b.visible.len() + pairs, surf.count());
        if remote.is_some() {
            assert!(pairs > 0);
        }
        for &i in &b.visible {
            let m = &b.maps[i];
            if m.family() != m.id {
                let other = b
                    .maps
                    .binary_search_by(|p| p.id.as_str().cmp(m.family()))
                    .unwrap();
                assert!(m.installed && !b.maps[other].installed);
            }
        }
    }
}
#[test]
fn tiers_sort_only_maps_and_picking_tracks_every_visible_pixel() {
    let mut b = catalogue();
    b.go(1);
    assert_eq!(b.visible[0], 1);
    assert_eq!(*b.visible.last().unwrap(), 99);
    let keys: Vec<_> = b
        .visible
        .iter()
        .map(|&i| (b.maps[i].tier == 0, b.maps[i].tier, i))
        .collect();
    assert!(keys.is_sorted());
    assert!(b.maps.windows(2).all(|pair| pair[0].id < pair[1].id));
    for screen in [[720., 480.], [1280., 800.], [1920., 1080.], [3840., 2160.]] {
        b.resize(screen);
        let l = b.layout;
        b.scroll.jump(2.65);
        let x = l.list[0] + 25.;
        assert_eq!(b.visible_maps().count(), l.rows + 1);
        for dy in 0..l.list[3] as usize {
            let at = [x, l.list[1] + dy as f32 + 0.5];
            let Hit::Map(index) = b.hit(at) else {
                panic!("missing row {at:?}")
            };
            assert!(inside(b.scroll.row(l.list, l.rows, index), at));
        }
        for y in [l.list[1] - 0.5, l.list[1] + l.list[3] + 0.5] {
            assert!(!matches!(b.hit([x, y]), Hit::Map(_)));
        }
        let index = b.scroll.first() + 1;
        let m = b.visible[index];
        let at = middle(b.scroll.row(l.list, l.rows, index));
        b.act(b.hit(at), 1);
        assert_eq!(b.selected().unwrap().id, b.maps[m].id);
        let mut wheel = Event::sample(1, 8, "");
        wheel.dy = -0.12;
        let old = b.scroll.position;
        b.input(&wheel, "", at);
        assert_eq!(b.scroll.position, old);
        assert!(b.scroll.advance(Instant::now() + Duration::from_secs(1)));
        assert!((b.scroll.position - old - 0.36).abs() < 0.001);
    }
    b.act(Hit::Tier(11), 1);
    assert!(b.visible.iter().all(|&i| b.maps[i].tier == 0));
    b.go(0);
    b.presence(
        Connection::Online,
        vec![rider("One", "surf_010"), rider("Two", "surf_012")],
    );
    assert_eq!(&b.visible[..2], &[10, 12]);
    assert_eq!(b.visible.len(), b.layout.rows);
    assert_eq!(b.visible.iter().filter(|&&i| i == 12).count(), 1);
}
#[test]
fn editions_move_to_their_own_tier() {
    let mut maps = editions(true, true);
    maps[0].tier = 3;
    maps[1].tier = 1;
    maps[2].tier = 5;
    let mut b = Browser::new(false);
    b.replace_maps(maps);
    b.go(1);
    assert_eq!(b.visible, [1, 0]);
    b.act(Hit::Edition(true), 1);
    assert_eq!(b.visible, [0, 2]);
    assert_eq!(b.selected_index, 1);
    assert_eq!(b.key.unwrap().map, "surf_boreas_css");
}
#[test]
fn headers_fit_titles_and_controls_at_every_scale() {
    for screen in [
        [720., 480.],
        [800., 480.],
        [1280., 800.],
        [1366., 768.],
        [1920., 1080.],
        [3840., 2160.],
    ] {
        let l = Layout::new(screen, true, true, false);
        let [_, y, _, height] = l.lab_toggle();
        let [stage, panel] = l.fitting();
        assert_eq!(stage[1], panel[1]);
        let margin = y - panel[1];
        assert!(margin >= 4. && (2. * margin + height - l.fitting_header()).abs() < 0.1);
        assert!(l.fitting_header() + 13. * l.scale < panel[3] * 0.138);
        let inset = (10. * l.scale).round();
        for (panel, strip) in [
            (l.left, l.filters),
            (l.social, l.social_tabs),
            (l.board, l.routes),
        ] {
            assert_eq!(strip[1] - panel[1] - l.header(), inset, "{screen:?}");
        }
        let above = l.source[1] - l.board[1];
        let below = l.header() - above - l.source[3];
        assert!(above.min(below) >= 4. * l.scale && (above - below).abs() <= 1.);
        assert!(l.banner[1] + l.banner[3] < l.board[1]);
        assert_eq!(l.banner[1] + l.banner[3] - l.play[1] - l.play[3], inset);
        let mut b = Browser::new(false);
        b.go(4);
        b.resize(screen);
        let [card, button] = b.layout.placeholder();
        assert!(inside(card, middle(button)));
        assert_eq!(b.hit(middle(button)), Hit::Back);
        assert_ne!(b.hit(middle(b.layout.play)), Hit::Back);
    }
}
#[test]
fn map_and_player_controls_move_with_their_hit_areas() {
    for screen in [[720., 480.], [1280., 720.], [1920., 1080.], [3840., 2160.]] {
        let mut b = catalogue();
        b.resize(screen);
        b.go(1);
        let l = b.layout;
        for (button, action) in [
            (part(l.filters, 4, 12), Hit::Tier(4)),
            (l.route(0, b.routes_visible()), Hit::Route(0)),
            (l.source, Hit::Source),
            (l.play, Hit::Load),
        ] {
            let [x, _] = middle(button);
            assert_eq!(b.hit([x, button[1]]), action);
            assert_eq!(b.hit([x, button[1] + button[3] - 1.]), action);
            assert_eq!(b.hit([x, button[1] - 1.]), Hit::None);
            assert_eq!(b.hit([x, button[1] + button[3]]), Hit::None);
        }
        if !b.people_open() {
            b.act(Hit::Players, 1);
        }
        for i in 0..2 {
            let tab = part(b.layout.social_tabs, i, 2);
            assert_eq!(b.hit(middle(tab)), Hit::Friends(i == 0));
            assert_eq!(b.hit([middle(tab)[0], tab[1] - 1.]), Hit::None);
        }
    }
}
#[test]
fn welcome_action_tracks_the_content_area_and_releases_to_live_maps() {
    let mut b = catalogue();
    for screen in [
        [720., 480.],
        [800., 480.],
        [1024., 768.],
        [1280., 800.],
        [1920., 1080.],
        [3440., 1440.],
        [3840., 2160.],
    ] {
        b.resize(screen);
        for status in [Connection::Unavailable, Connection::Disconnected] {
            b.presence(status, vec![]);
            let l = &b.layout;
            let [x, y, w, h] = l.play;
            assert!(inside(l.welcome(), [x, y]) && inside(l.welcome(), [x + w, y + h]));
            assert_eq!(
                b.hit(middle(l.play)),
                if status == Connection::Disconnected {
                    Hit::Retry
                } else {
                    Hit::Back
                }
            );
            for i in 0..PAGES.len() {
                assert_eq!(b.hit(middle(part(l.nav, i, PAGES.len()))), Hit::Page(i));
            }
        }
        b.presence(Connection::Online, vec![rider("Azure", "surf_001")]);
        assert!(b.selected().is_some());
        assert!(inside(b.layout.detail, middle(b.layout.play)));
        assert_eq!(b.hit(middle(b.layout.play)), Hit::Load);
        b.presence(Connection::Online, vec![]);
        assert_eq!(b.visible.len(), b.layout.rows);
        assert_eq!(b.hit(middle(b.layout.play)), Hit::Load);
        assert!(
            b.visible_maps()
                .all(|m| m.installed && (1..=3).contains(&m.tier))
        );
        for tier in 1..=3 {
            assert!(b.visible_maps().any(|m| m.tier == tier));
        }
    }
}
#[cfg(feature = "rooms")]
#[test]
fn suggested_lobby_starts_a_map_without_an_occupied_join() {
    let mut b = catalogue();
    b.presence(Connection::Online, vec![]);
    let id = b.selected().unwrap().id.clone();
    let mut c = Console::new("", false);
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    c.browser_event(&Event::sample(0, 2, "return"), "return");
    assert_eq!(c.actions.pop_front(), Some(format!("map {id}")));
    assert!(c.browser.unwrap().pending_join.is_none());
}
#[test]
fn lobby_first_filters_and_exact_target() {
    let mut b = catalogue();
    assert_eq!(b.page, 0);
    assert!(b.visible.is_empty());
    assert_eq!(b.hit(middle(b.layout.play)), Hit::Back);
    b.act(Hit::Back, 1);
    b.act(Hit::Tier(2), 1);
    b.text("SURF_002", false, false);
    assert_eq!(b.visible, [2]);
    b.change_route(3);
    let before = b.layout.board;
    let live = vec![
        rider("Mint", "surf_007"),
        rider("Sky", "surf_007"),
        rider("Blue", ""),
        rider("A", "surf_090"),
    ];
    b.presence(Connection::Online, live.clone());
    b.act(Hit::Friends(true), 1);
    assert_eq!(b.people, [0]);
    b.act(Hit::Person(0), 1);
    assert_eq!(b.page, 0);
    assert_eq!(&b.visible[..2], &[7, 90]);
    assert_eq!(b.visible.len(), b.layout.rows);
    assert!(b.key.is_none());
    assert_eq!(b.target.as_deref(), Some("Mint"));
    assert!(b.roster);
    let mut next = live;
    next[0].route = Some((2, 0));
    b.presence(Connection::Online, next.clone());
    assert_eq!(b.playing(b.selected().unwrap()).count(), 2);
    next[0].map = "surf_003".into();
    b.presence(Connection::Online, next);
    assert!(b.target.is_none());
    b.go(1);
    assert_eq!(b.visible, [2]);
    assert_eq!(b.route, (0, 3));
    assert_eq!(b.layout.board, before);
    b.go(0);
    b.presence(Connection::Disconnected, vec![]);
    assert!(b.visible.is_empty());
}
#[test]
fn room_only_maps_follow_presence_and_have_live_routes() {
    let mut b = catalogue();
    b.presence(Connection::Online, vec![rider("Mint", "private_a")]);
    assert_eq!(b.selected().unwrap().id, "private_a");
    assert!(b.key.is_none());
    assert_eq!(b.routes, [(0, 0), (0, 3)]);
    b.go(1);
    b.presence(Connection::Online, vec![rider("Mint", "private_b")]);
    assert_eq!(b.maps.len(), 101);
    assert!(b.maps.iter().all(|m| m.id != "private_a"));
    b.presence(Connection::Disconnected, vec![]);
    assert_eq!(b.maps.len(), 100);
    assert_eq!(b.visible.len(), 100);
}
#[test]
fn clearing_search_keeps_enter_on_the_visible_selection() {
    let mut b = catalogue();
    b.go(1);
    b.text("09", false, false);
    b.select(6);
    let current = b.selected().unwrap().id.clone();
    b.text("", true, true);
    assert_eq!(b.selected().unwrap().id, current);
    assert!(b.visible_maps().any(|m| m.id == current));
    assert_eq!(b.visible.len(), 100);
}
#[test]
fn rider_controls_and_disclosure_dont_navigate_or_load_a_map() {
    use crate::rider;
    let mut c = Console::new("", false);
    assert_eq!(
        rider::paint(&c),
        [rider::FINISHES[0].1, rider::FINISHES[6].1]
    );
    c.run("rider_shell #0102FE; rider_trim #ffffff");
    assert_eq!(rider::paint(&c), [0x0102fe, 0xffffff]);
    for bad in [
        "#acdc", "#abcdeg", "#1234567", "16777216", "-1", "NaN", "12.5",
    ] {
        assert!(c.set("rider_shell", bad, true).is_err());
    }
    let mut b = catalogue();
    for screen in [[720., 480.], [1024., 768.], [1280., 720.], [3840., 2160.]] {
        b.resize(screen);
        let rail = b.rail;
        b.go(rider::PAGE);
        assert!(b.fitting(&c, 0.).is_some());
        for row in 0..2 {
            for i in 0..rider::FINISHES.len() {
                assert_eq!(b.hit(middle(b.layout.swatch(row, i))), Hit::Paint(row, i));
            }
        }
        for i in 0..rider::STANCES.len() {
            assert_eq!(b.hit(middle(b.layout.stance(i))), Hit::Stance(i));
        }
        for right in [true, false] {
            assert_eq!(b.hit(middle(b.layout.turn(right))), Hit::Turn(right));
        }
        assert_eq!(b.hit(middle(b.layout.model_switch())), Hit::Model);
        assert_eq!(b.hit(middle(b.layout.lab_toggle())), Hit::Lab);
        b.act(Hit::Lab, 1);
        for i in 0..rider::SURFACES.len() {
            assert_eq!(
                b.hit(middle(b.layout.lab_row(4, i, rider::SURFACES.len()))),
                Hit::Surface(i)
            );
        }
        for i in 0..4 {
            assert_eq!(b.hit(middle(b.layout.lab_row(0, i, 4))), Hit::Gear(i));
            assert_eq!(b.hit(middle(b.layout.lab_row(1, i, 4))), Hit::Inspect(i));
        }
        for (i, hit) in [Hit::Freeze, Hit::Shutter, Hit::Crash]
            .into_iter()
            .enumerate()
        {
            assert_eq!(b.hit(middle(b.layout.lab_row(2, i, 3))), Hit::Pitch(i));
            assert_eq!(b.hit(middle(b.layout.lab_row(3, i, 3))), hit);
        }
        b.act(Hit::Lab, 1);
        b.act(Hit::Players, 1);
        assert!(b.drawer() && b.fitting(&c, 0.).is_none());
        b.act(Hit::Players, 1);
        assert!(!b.drawer() && b.fitting(&c, 0.).is_some());
        b.go(0);
        assert_eq!(rail, b.rail);
    }
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    for key in ["f4", "space", "right", "return"] {
        c.browser_event(&Event::sample(1, 2, key), key);
    }
    assert_eq!(c.browser.as_ref().unwrap().stance, 2);
    for key in ["l", "b", "h", "p", "k", "t"] {
        c.browser_event(&Event::sample(1, 2, key), key);
    }
    let controls = c.browser.as_ref().unwrap().controls;
    assert!(controls.lab && controls.closed && !controls.paused);
    assert_eq!((controls.mode, controls.crash, controls.surface), (1, 1, 1));
    assert!(c.set("rider_gear", "4", true).is_err());
    assert!(c.set("rider_gear", "1.5", true).is_err());
    assert!(c.actions.is_empty());
    c.browser_event(&Event::sample(1, 2, "escape"), "escape");
    assert_eq!(c.browser.as_ref().unwrap().page, 0);
}
#[test]
fn single_strip_is_stable_and_clickable() {
    let mut b = catalogue();
    b.go(1);
    for [w, h] in [
        [720., 480.],
        [1024., 768.],
        [1280., 720.],
        [1536., 864.],
        [1920., 1080.],
        [3840., 2160.],
    ] {
        b.resize([w, h]);
        b.select(0);
        assert_eq!(b.routes_visible(), 9);
        let (list, board) = (b.layout.list, b.layout.board_list);
        for i in [0, 3, 8, 5, 6, 0] {
            let position = middle(b.layout.route(i, 9));
            let hit = b.hit(position);
            assert_eq!(hit, Hit::Route(i));
            b.act(hit, 1);
            assert_eq!(b.layout.list, list);
            assert_eq!(b.layout.board_list, board);
            assert_eq!(
                b.route,
                if i > 5 {
                    ((i - 5) as u16, 0)
                } else {
                    (0, i as u16)
                }
            );
        }
        select_id(&mut b, 7);
        b.change_route(153);
        assert_eq!(b.route, (3, 0));
        assert_eq!(b.route_first + b.routes_visible(), 154);
        b.change_route(0);
        assert_eq!(b.route_first, 0);
        assert_eq!(b.layout.board_list, board);
    }
}
fn click(c: &mut Console, rect: Rect, clicks: i32) {
    let mut e = Event::sample(0, 6, "");
    e.key = 1;
    e.clicks = clicks;
    [e.x, e.y] = middle(rect);
    c.browser_event(&e, "");
}
#[test]
fn offline_browse_maps_plays_and_resumes_without_a_console_command() {
    let mut c = Console::new("", false);
    let mut b = catalogue();
    b.resize(c.screen());
    c.picker.open = true;
    c.picker.launch = true;
    c.browser = Some(Box::new(b));
    let enter = Event::sample(0, 2, "return");
    c.browser_event(&enter, "return");
    assert_eq!(c.browser.as_ref().unwrap().page, 1);
    assert!(c.actions.is_empty());
    c.browser_event(&Event::sample(0, 2, "down"), "down");
    c.browser_event(&enter, "return");
    assert_eq!(c.actions.pop_front().as_deref(), Some("map surf_012"));
    assert!(!c.picker.open);
    #[cfg(feature = "rooms")]
    assert!(c.browser.as_ref().unwrap().pending_join.is_none());

    c.enter_level("SURF_012", false);
    c.picker.open = true;
    let l = c.browser.as_ref().unwrap().layout;
    click(&mut c, l.play, 1);
    assert!(
        !c.picker.open && c.actions.is_empty(),
        "resume must not restart"
    );
    c.picker.open = true;
    click(&mut c, part(l.nav, 0, PAGES.len()), 1);
    let welcome = c.browser.as_ref().unwrap().layout.play;
    click(&mut c, welcome, 1);
    assert_eq!(c.browser.as_ref().unwrap().page, 1);
    click(&mut c, row(l.list, 2, l.rows), 1);
    assert!(c.picker.open && c.actions.is_empty());
    click(&mut c, row(l.list, 2, l.rows), 2);
    assert_eq!(c.actions.pop_front().as_deref(), Some("map surf_023"));
    assert!(!c.picker.open);
    c.enter_level("surf_023", false);
    c.picker.open = true;
    click(&mut c, row(l.list, 0, l.rows), 1);
    click(&mut c, l.play, 1);
    assert_eq!(c.actions.pop_front().as_deref(), Some("map surf_001"));
}
#[test]
fn a_controller_walks_the_maps_and_starts_one() {
    use crate::console::pad::{self, tests::press};
    let mut c = Console::new("", false);
    c.resize([1280., 800.]);
    let mut b = catalogue();
    b.resize([1280., 800.]);
    b.start_maps();
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    c.picker.launch = true;
    c.pad_device(Some(pad::Style::Deck), "Steam Deck");
    let map = |c: &Console| c.browser.as_ref().unwrap().selected_index;
    press(&mut c, 12); // it was not in use yet: where am I?
    let from = map(&c);
    assert!(c.pad.focus.is_some());
    // Further than the list shows, so it has to scroll.
    for i in 1..=30 {
        press(&mut c, 12);
        for _ in 0..20 {
            c.browser
                .as_mut()
                .unwrap()
                .scroll
                .advance(Instant::now() + Duration::from_secs(i));
        }
        assert_eq!(map(&c), from + i as usize);
    }
    let [x, y, w, h] = c.pad.focus.unwrap();
    let list = c.browser.as_ref().unwrap().layout.list;
    assert!(w > 100. && h > 10. && x >= list[0] - 1. && y >= list[1] - 1.);
    // To the button beside the list and back to the same map.
    press(&mut c, 14);
    assert_eq!(map(&c), from + 30);
    press(&mut c, 13);
    assert_eq!(map(&c), from + 30);
    press(&mut c, pad::B);
    assert!(c.picker.open && c.actions.is_empty());
    // Out of the game: the menu button, and only when it is meant.
    press(&mut c, pad::START);
    let note = &c.browser.as_ref().unwrap().note;
    assert_eq!(note, "Press Menu again to quit");
    assert!(c.picker.open && c.actions.is_empty());
    press(&mut c, pad::START);
    assert_eq!(c.actions.pop_front().as_deref(), Some("quit"));
    press(&mut c, pad::RB);
    assert_eq!(c.browser.as_ref().unwrap().page, 2);
    press(&mut c, pad::LB);
    press(&mut c, 12);
    assert_eq!(c.browser.as_ref().unwrap().page, 1);
    // At once, while the list is still on its way: this map and no other.
    let b = c.browser.as_ref().unwrap();
    let chosen = format!("map {}", b.selected().unwrap().name);
    press(&mut c, pad::A);
    assert_eq!(c.actions.pop_front(), Some(chosen));
}
#[test]
fn unavailable_never_falls_back_to_local_for_a_lobby_or_target() {
    let mut b = catalogue();
    b.presence(Connection::Online, vec![rider("Mint", "surf_007")]);
    b.status = Connection::Unavailable;
    assert!(b.play_access(false).is_err());
    b.go(1);
    assert!(b.play_access(false).is_err());
    b.players.clear();
    b.target = Some("Mint".into());
    assert!(b.play_access(false).is_err());
    b.target = None;
    assert!(b.play_access(true).is_err());
    assert!(b.play_access(false).is_ok());
    #[cfg(feature = "rooms")]
    {
        let mut c = Console::new("", false);
        c.invited = true;
        c.picker.open = true;
        c.browser = Some(Box::new(b));
        c.browser_event(&Event::sample(0, 2, "return"), "return");
        assert!(c.picker.open && c.actions.is_empty());
    }
}
#[test]
fn missing_files_and_pending_connections_cannot_start_a_map() {
    let mut c = Console::new("", false);
    let mut b = catalogue();
    b.go(1);
    select_id(&mut b, 91);
    c.picker.open = true;
    c.picker.launch = true;
    c.browser = Some(Box::new(b));
    let e = Event::sample(1, 2, "return");
    c.browser_event(&e, "return");
    assert!(c.actions.is_empty() && c.picker.open);
    select_id(c.browser.as_mut().unwrap(), 1);
    // Without the server: no lobby can be joined, but every map can be played.
    for status in [Connection::Connecting, Connection::Disconnected] {
        let b = c.browser.as_mut().unwrap();
        b.status = status;
        b.target = Some("Mint".into());
        c.browser_event(&e, "return");
        assert!(c.actions.is_empty() && c.picker.open);
        let b = c.browser.as_mut().unwrap();
        b.target = None;
        assert!(b.play_access(true).is_ok());
        assert_eq!(b.hit(middle(b.layout.play)), Hit::Load);
        b.page = 0;
        assert!(b.play_access(true).is_err());
        b.page = 1;
    }
    let b = c.browser.as_mut().unwrap();
    b.status = Connection::Online;
    select_id(b, 91);
    c.browser_event(&e, "return");
    assert!(c.actions.is_empty() && c.picker.open);
    select_id(c.browser.as_mut().unwrap(), 1);
    c.browser_event(&e, "return");
    assert_eq!(c.actions.pop_front().as_deref(), Some("map surf_001"));
    assert!(!c.picker.open);
}
#[test]
fn cannot_resume_a_mismatched_peer_or_a_connecting_lobby() {
    let mut c = Console::new("surf_007", false);
    let mut b = catalogue();
    b.presence(Connection::Online, vec![rider("Mint", "surf_007")]);
    b.current_build = Some([9; 32]);
    b.target = Some("Mint".into());
    c.picker.open = true;
    c.browser = Some(Box::new(b));
    let e = Event::sample(1, 2, "return");
    c.browser_event(&e, "return");
    assert!(c.picker.open && c.actions.is_empty());
    let b = c.browser.as_mut().unwrap();
    assert!(b.note.contains("BSP"));
    b.current_build = Some([1; 32]);
    b.status = Connection::Connecting;
    c.browser_event(&e, "return");
    assert!(c.picker.open && c.actions.is_empty());
    c.browser.as_mut().unwrap().status = Connection::Online;
    c.browser_event(&e, "return");
    assert!(!c.picker.open && c.actions.is_empty());
}
#[cfg(feature = "rooms")]
#[test]
fn retry_only_uses_the_existing_invitation_once() {
    let mut c = Console::new("", false);
    let mut b = catalogue();
    b.status = Connection::Disconnected;
    let hit = b.hit(middle(b.layout.play));
    assert_eq!(b.act(hit, 1), Hit::Retry);
    c.picker.open = true;
    c.browser = Some(Box::new(b));
    let e = Event::sample(1, 2, "f6");
    c.browser_event(&e, "f6");
    assert!(c.room_actions.is_empty());
    c.invited = true;
    c.browser_event(&e, "f6");
    c.browser_event(&e, "f6");
    assert_eq!(c.room_actions.len(), 1);
    assert!(c.browser.unwrap().status == Connection::Connecting);
}
#[test]
fn presence_and_route_selection_do_not_rebuild_catalogue() {
    let mut b = catalogue();
    b.presence(Connection::Online, vec![rider("Sky", "surf_008")]);
    b.go(1);
    select_id(&mut b, 78);
    let pos = (b.scroll.position, b.selected_index);
    let rev = b.revision;
    b.presence(Connection::Online, b.players.clone());
    assert_eq!(rev, b.revision);
    let mut p = b.players.clone();
    p[0].route = Some((1, 0));
    b.presence(Connection::Online, p);
    b.change_route(4);
    assert_eq!(pos, (b.scroll.position, b.selected_index));
    assert_eq!(b.route, (0, 4));
    assert_eq!(b.key.unwrap().map, "surf_078");
}

#[cfg(feature = "rooms")]
mod arenas {
    use super::*;
    use arena::Action;
    use surf_rooms::arena::{BUILD, LIMIT, MAP};

    fn peer(name: &str, mode: Arena) -> Player {
        Player {
            build: BUILD,
            ..rider(name, mode.key())
        }
    }
    fn ready() -> Browser {
        let mut b = Browser::new(false);
        b.arena_available = [true; 2];
        b.presence(Connection::Online, vec![]);
        b.replace_maps(vec![Map {
            installed: true,
            public: true,
            tier: 2,
            ..Map::new(MAP)
        }]);
        b
    }
    fn key(b: &mut Browser, key: &str) -> Hit {
        b.input(&Event::sample(0, 2, key), key, [0.; 2])
    }
    #[test]
    fn pinned_rows_share_pixel_geometry_but_not_selection_or_boards() {
        let mut b = ready();
        for screen in [[720., 480.], [1280., 720.], [1920., 1080.], [3840., 2160.]] {
            b.resize(screen);
            assert_eq!(b.visible, [0]);
            let l = b.layout;
            assert!(l.list[1] >= l.arenas[1] + l.arenas[3]);
            for (i, mode) in Arena::BOTH.into_iter().enumerate() {
                let at = middle(row(l.arenas, i, 2));
                assert_eq!(b.hit(at), Hit::Arena(mode));
                let mut e = Event::sample(0, 6, "");
                [e.x, e.y] = at;
                e.key = 1;
                e.clicks = 1;
                assert_eq!(b.input(&e, "", at), Hit::None);
                assert_eq!(b.arena_selection(), Some(mode));
                assert!(b.selected().is_none() && b.key.is_none() && b.roster);
                assert_eq!(b.hit(middle(l.source)), Hit::None);
                assert_eq!(b.hit(middle(l.play)), Hit::Load);
                e.clicks = 2;
                assert_eq!(b.input(&e, "", at), Hit::Load);
                assert_eq!(b.arena_join, None);
            }
            key(&mut b, "down");
            assert_eq!(b.selected().unwrap().id, MAP);
            assert_eq!(b.key.as_ref().unwrap().map, MAP);
            key(&mut b, "up");
            assert_eq!(b.arena_selection(), Some(Arena::Bomb));
            key(&mut b, "home");
            assert_eq!(b.arena_selection(), Some(Arena::Battle));
            b.go(1);
            assert_eq!(b.arena_count(), 0);
            assert_eq!(b.selected().unwrap().id, MAP);
            b.go(0);
            assert_eq!(b.arena_selection(), Some(Arena::Battle));
            key(&mut b, "end");
        }
    }
    #[test]
    fn directory_aliases_never_become_maps_or_ordinary_occupants() {
        let mut b = ready();
        let players = vec![
            peer("Mint", Arena::Bomb),
            peer("Red", Arena::Battle),
            rider("Old", Arena::Battle.key()),
            rider("Surfer", MAP),
        ];
        b.presence(Connection::Online, players.clone());
        assert_eq!(b.arena_players(Arena::Battle).count(), 1);
        assert_eq!(b.arena_players(Arena::Bomb).count(), 1);
        assert_eq!(b.playing(b.selected().unwrap()).count(), 1);
        assert_eq!(b.visible, [0]);
        assert_eq!(b.maps.len(), 1);
        b.act(Hit::Person(2), 1);
        assert!(b.note.contains("different arena build"));
        assert!(b.target.is_none());
        b.act(Hit::Person(0), 1);
        assert_eq!(b.arena_selection(), Some(Arena::Bomb));
        assert_eq!(b.target.as_deref(), Some("Mint"));
        let mut c = Console::new("", false);
        c.browser = Some(Box::new(b));
        c.picker.open = true;
        c.browser_event(&Event::sample(0, 2, "return"), "return");
        assert_eq!(c.actions.pop_front(), Some(format!("map {MAP}")));
        let mut b = c.browser.unwrap();
        assert_eq!(b.arena_join, Some(Arena::Bomb));
        assert!(matches!(b.pending_join, Some(Join::Player(ref name, BUILD)) if name == "Mint"));
        b.presence(Connection::Online, players[1..].to_vec());
        assert!(b.target.is_none());
        assert_eq!(b.arena_selection(), Some(Arena::Bomb));
        assert_eq!(b.arena_players(Arena::Bomb).count(), 0);
    }
    #[test]
    fn same_bsp_switches_travel_and_only_same_destination_resumes() {
        for (current, desired) in [
            (None, Some(Arena::Battle)),
            (Some(Arena::Battle), Some(Arena::Bomb)),
            (Some(Arena::Bomb), None),
            (Some(Arena::Bomb), Some(Arena::Bomb)),
        ] {
            let mut c = Console::new(MAP, false);
            let mut b = ready();
            b.arena_current = current;
            if let Some(mode) = desired {
                b.select_arena(mode);
            }
            c.browser = Some(Box::new(b));
            c.picker.open = true;
            c.browser_event(&Event::sample(0, 2, "return"), "return");
            let b = c.browser.unwrap();
            assert!(b.pending_join.is_none());
            if current == desired {
                assert!(c.actions.is_empty());
                assert_eq!(b.arena_join, None);
            } else {
                assert_eq!(c.actions.pop_front(), Some(format!("map {MAP}.bsp")));
                assert_eq!(b.arena_join, desired);
            }
        }
    }
    #[test]
    fn blocked_entries_never_queue_travel_or_silently_start_a_solo_map() {
        let mut c = Console::new("", false);
        c.picker.open = true;
        c.browser = Some(Box::new(ready()));
        for action in [
            Action::Update,
            Action::Missing,
            Action::Full,
            Action::Unavailable,
        ] {
            let b = c.browser.as_mut().unwrap();
            b.select_arena(Arena::Battle);
            match action {
                Action::Update => b.maps[0].arena_mismatch = true,
                Action::Missing => b.replace_maps(vec![]),
                Action::Full => b.presence(
                    Connection::Online,
                    (0..LIMIT)
                        .map(|i| peer(&i.to_string(), Arena::Battle))
                        .collect(),
                ),
                _ => b.arena_available[0] = false,
            }
            assert_eq!(b.arena_action(Arena::Battle), action);
            c.browser_event(&Event::sample(0, 2, "return"), "return");
            let b = c.browser.as_ref().unwrap();
            assert_eq!(b.note, action.reason());
            assert!(b.arena_join.is_none() && c.actions.is_empty() && c.picker.open);
        }
        let b = c.browser.as_mut().unwrap();
        b.presence(Connection::Disconnected, vec![]);
        assert_eq!(key(b, "return"), Hit::Retry);
        assert_eq!(b.arena_action(Arena::Bomb), Action::Unavailable);
    }
}
