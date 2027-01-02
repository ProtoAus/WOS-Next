// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::console::browser::{Connection, layout::inside};
use surf_rooms::cup::{Listing, Rider};

fn room() -> Snapshot {
    Snapshot {
        me: 1,
        room: Some(Match {
            id: 42,
            host: 1,
            seconds: 300,
            tiers: 1,
            riders: vec![
                Rider {
                    id: 1,
                    name: "Host".into(),
                    seated: true,
                    ..Rider::default()
                },
                Rider {
                    id: 2,
                    name: "Guest".into(),
                    ..Rider::default()
                },
            ],
            ..Match::default()
        }),
        ..Snapshot::default()
    }
}
fn maps(n: usize) -> Vec<catalogue::Map> {
    (0..n)
        .map(|i| catalogue::Map {
            installed: true,
            public: true,
            timed: vec![(0, 0)],
            tier: 1,
            ..catalogue::Map::new(&format!("Surf_{i:02}"))
        })
        .collect()
}
fn hit(b: &mut Browser, button: Button) {
    let [x, y, w, h] = b
        .cup_buttons()
        .into_iter()
        .find(|(value, _)| *value == button)
        .unwrap()
        .1;
    let mut e = Event::sample(0, 6, "");
    e.key = 1;
    e.clicks = 1;
    e.x = x + w / 2.;
    e.y = y + h / 2.;
    assert_eq!(b.hit([e.x, e.y]), Hit::Cup(button));
    assert_eq!(b.input(&e, "", [0.; 2]), Hit::None);
}
fn press(b: &mut Browser, key: &str) {
    b.input(&Event::sample(0, 2, key), key, [0.; 2]);
}
#[test]
fn watch_is_clickable_with_or_without_ordinary_lobbies() {
    let snapshot = Snapshot {
        me: 2,
        list: vec![Listing {
            id: 42,
            host: "Host".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    for screen in [[720., 480.], [1280., 720.], [1920., 1080.], [3840., 2160.]] {
        let mut b = Browser::new(false);
        b.resize(screen);
        b.cup_update(Some(&snapshot));
        for populated in [false, true] {
            if populated {
                b.presence(Connection::Online, vec![]);
                b.replace_maps(maps(20));
            }
            assert_eq!(b.selected().is_some(), populated);
            hit(&mut b, Button::Watch(42));
            assert_eq!(
                b.cup.pending.pop_front(),
                Some(snapshot.command(Action::Watch(42)))
            );
        }
        b.go(PAGE);
        hit(&mut b, Button::Create);
        assert_eq!(
            b.cup.pending.pop_front(),
            Some(snapshot.command(Action::Create))
        );
    }
}
#[test]
fn host_configures_when_catalogue_arrives_and_only_begins_after_matching_ack() {
    let mut s = room();
    let mut b = Browser::new(false);
    b.cup_update(Some(&s));
    assert_eq!(b.page, PAGE);
    assert!(b.cup.pending.is_empty());
    let mut maps = maps(30);
    maps[0].tier = 0;
    maps[1].mode = Some(Mode::Bhop);
    maps[2].timed.clear();
    maps[3].tier = 4;
    b.replace_maps(maps);
    let Action::Configure {
        seconds,
        tiers,
        pool,
    } = b.cup.pending.pop_front().unwrap().action
    else {
        panic!()
    };
    assert_eq!((seconds, tiers, pool.len()), (300, 1, 16));
    for (i, map) in pool.iter().enumerate() {
        assert!(map.id.as_str() >= "surf_04" && map.tier == 1);
        assert!(!pool[..i].contains(map));
    }
    let revision = b.revision;
    let received = b.cup.received;
    b.cup_update(Some(&s));
    assert_eq!((revision, received), (b.revision, b.cup.received));
    assert!(b.cup.pending.is_empty());
    hit(&mut b, Button::Map(3));
    let Action::Configure { pool: next, .. } = b.cup.pending.pop_front().unwrap().action else {
        panic!()
    };
    for i in 0..16 {
        assert_eq!(pool[i] == next[i], i != 3);
    }
    assert!(!pool.contains(&next[3]));
    hit(&mut b, Button::Seat(2, true));
    assert_eq!(
        b.cup.pending.pop_front(),
        Some(s.command(Action::Seat(2, true)))
    );
    s.room.as_mut().unwrap().riders[1].seated = true;
    s.room.as_mut().unwrap().pool = pool;
    b.cup_update(Some(&s));
    assert_eq!(b.cup.primary(s.room.as_ref().unwrap()), None);
    s.room.as_mut().unwrap().pool = next;
    b.cup_update(Some(&s));
    hit(&mut b, Button::Primary);
    assert_eq!(b.cup.pending.pop_front(), Some(s.command(Action::Begin)));
}
#[test]
fn settings_are_bounded_and_tiers_combine() {
    let mut b = Browser::new(false);
    let mut maps = maps(4);
    maps[3].tier = 10;
    b.replace_maps(maps);
    let mut s = room();
    s.room.as_mut().unwrap().riders[1].seated = true;
    b.cup_update(Some(&s));
    let Action::Configure { pool, .. } = b.cup.pending.pop_front().unwrap().action else {
        panic!()
    };
    s.room.as_mut().unwrap().pool = pool;
    b.cup_update(Some(&s));
    assert!(b.cup.primary(s.room.as_ref().unwrap()).is_none());
    hit(&mut b, Button::Tier(512));
    assert!(
        matches!(b.cup.pending.pop_front().unwrap().action,Action::Configure{tiers:513,pool,..} if pool.len()==4)
    );
    let buttons = b.cup_buttons();
    assert_eq!(
        buttons
            .iter()
            .filter(|(b, _)| matches!(b, Button::Tier(_)))
            .count(),
        10
    );
    assert_eq!(
        buttons
            .iter()
            .filter(|(b, _)| matches!(b, Button::Seconds(_)))
            .count(),
        5
    );
    for expected in ROUND_SECONDS {
        hit(&mut b, Button::Seconds(expected));
        b.input(&Event::sample(0, 4, "123"), "", [0.; 2]);
        assert_eq!(b.cup.settings(b.cup.room().unwrap()).0, expected);
        assert!(
            matches!(b.cup.pending.pop_front().unwrap().action,Action::Configure{seconds,..} if seconds==expected)
        );
    }
    assert_eq!(b.page, PAGE);
    assert!(b.query.is_empty());
}
#[test]
fn consecutive_ban_and_pick_require_new_selection_and_confirmation() {
    let mut b = Browser::new(false);
    let mut s = room();
    let m = s.room.as_mut().unwrap();
    m.phase = Phase::Veto;
    m.order = vec![2, 1];
    m.pool = (0..4)
        .map(|i| Map {
            id: format!("surf_{i}"),
            tier: 1,
        })
        .collect();
    m.decisions = vec![0];
    b.cup_update(Some(&s));
    assert!(
        !b.cup_buttons()
            .iter()
            .any(|(button, _)| *button == Button::Map(0))
    );
    hit(&mut b, Button::Map(3));
    assert!(b.cup.pending.is_empty());
    hit(&mut b, Button::Primary);
    assert_eq!(
        b.cup.pending.pop_front(),
        Some(s.command(Action::Choose { turn: 1, index: 3 }))
    );
    press(&mut b, "return");
    s.room.as_mut().unwrap().decisions.push(3);
    b.cup_update(Some(&s));
    press(&mut b, "return");
    assert!(b.cup.pending.is_empty());
    hit(&mut b, Button::Map(1));
    let mut held = Event::sample(0, 2, "return");
    held.clicks = 1;
    b.input(&held, "return", [0.; 2]);
    assert!(b.cup.pending.is_empty());
    press(&mut b, "return");
    assert_eq!(
        b.cup.pending.pop_front(),
        Some(s.command(Action::Choose { turn: 2, index: 1 }))
    );
    s.room.as_mut().unwrap().decisions.push(1);
    b.cup_update(Some(&s));
    assert!(
        !b.cup_buttons()
            .iter()
            .any(|(button, _)| matches!(button, Button::Map(_)))
    );
}
#[test]
fn host_launches_and_only_an_active_racer_can_ready() {
    let mut b = Browser::new(false);
    let mut s = room();
    let m = s.room.as_mut().unwrap();
    m.phase = Phase::Locked;
    m.schedule = vec![0, 1];
    m.pool = vec![
        Map {
            id: "surf_a".into(),
            tier: 1,
        },
        Map {
            id: "surf_b".into(),
            tier: 1,
        },
    ];
    b.cup_update(Some(&s));
    hit(&mut b, Button::Primary);
    assert_eq!(b.cup.pending.pop_front(), Some(s.command(Action::Launch)));
    let m = s.room.as_mut().unwrap();
    m.phase = Phase::Warmup;
    m.riders[0].loaded = true;
    b.cup_update(Some(&s));
    hit(&mut b, Button::Primary);
    assert_eq!(b.cup.pending.pop_front(), Some(s.command(Action::Ready)));
    s.room.as_mut().unwrap().riders[0].out = true;
    b.cup_update(Some(&s));
    assert!(b.cup.primary(s.room.as_ref().unwrap()).is_none());
    hit(&mut b, Button::Leave);
    assert_eq!(b.cup.pending.pop_front(), Some(s.command(Action::Leave)));
}
#[test]
fn compact_and_wide_controls_share_hit_geometry_and_fit() {
    let mut s = room();
    let m = s.room.as_mut().unwrap();
    m.riders[1].seated = true;
    m.pool = (0..16)
        .map(|i| Map {
            id: format!("surf_{i}"),
            tier: 1,
        })
        .collect();
    let mut b = Browser::new(false);
    b.cup_update(Some(&s));
    for screen in [
        [720., 480.],
        [1060., 720.],
        [1280., 720.],
        [1920., 1080.],
        [3840., 2160.],
    ] {
        b.resize(screen);
        for (button, [x, y, w, h]) in b.cup_buttons() {
            assert!(
                w > 0.
                    && h > 0.
                    && inside(b.layout.welcome(), [x, y])
                    && inside(b.layout.welcome(), [x + w - 1., y + h - 1.])
            );
            assert_eq!(b.hit([x + w / 2., y + h / 2.]), Hit::Cup(button));
        }
    }
}

#[test]
fn watcher_never_configures_and_disconnect_clears_queued_room_actions() {
    let mut b = Browser::new(false);
    let mut s = room();
    s.me = 2;
    b.cup_update(Some(&s));
    b.replace_maps(maps(20));
    assert!(b.cup.pending.is_empty());
    assert!(!b.cup.host());
    assert!(
        b.cup_buttons()
            .iter()
            .all(|(button, _)| *button == Button::Leave)
    );
    let m = s.room.as_mut().unwrap();
    m.phase = Phase::Warmup;
    m.riders[1].loaded = true;
    b.cup_update(Some(&s));
    assert!(b.cup.primary(s.room.as_ref().unwrap()).is_none());
    hit(&mut b, Button::Leave);
    b.cup_update(None);
    assert!(b.cup.pending.is_empty());
    assert!(b.cup_buttons().is_empty());
    assert!(!b.tournament_page());
}
#[test]
fn maps_the_server_lacks_are_drawn_again_without_asking_twice() {
    let mut s = room();
    let mut b = Browser::new(false);
    b.cup_update(Some(&s));
    b.replace_maps(maps(20));
    let has = |id: &str| id < "surf_06";
    let mut rounds = 0;
    loop {
        let Some(Action::Configure { pool, .. }) = b.cup.pending.pop_front().map(|c| c.action)
        else {
            break;
        };
        rounds += 1;
        let m = s.room.as_mut().unwrap();
        m.bad = pool
            .iter()
            .enumerate()
            .map(|(i, map)| u16::from(!has(&map.id)) << i)
            .sum();
        m.pool = pool;
        b.cup_update(Some(&s));
        assert!(rounds < 20);
    }
    let m = s.room.as_ref().unwrap();
    assert!(m.bad == 0 && m.pool.len() == 6 && m.pool.iter().all(|p| has(&p.id)));
    assert!(b.cup.primary(m).is_none(), "one racer");
}

fn entry(rank: u32, name: &str, guest: bool) -> surf_rooms::cup::ladder::Entry {
    surf_rooms::cup::ladder::Entry {
        rank,
        name: name.into(),
        guest,
        rating: 1000,
        medals: [1, 0, 2],
        cups: 3,
    }
}
fn standings(guest: bool) -> std::sync::Arc<surf_rooms::cup::ladder::Standings> {
    let top: Vec<_> = (1..=50)
        .map(|i| entry(i, &format!("Rider{i}-{i:05}"), i % 2 == 0))
        .collect();
    std::sync::Arc::new(surf_rooms::cup::ladder::Standings {
        me: Some(entry(3, "Guest-12345", guest)),
        players: 120,
        top: top.into(),
        racers: vec![],
    })
}
#[test]
fn rankings_open_scroll_and_close_without_leaving_the_page() {
    let none = Snapshot::default();
    let mut b = Browser::new(false);
    b.cup_update(Some(&none));
    b.go(PAGE);
    let open = |b: &Browser| b.cup_buttons().iter().any(|x| x.0 == Button::Ranks(true));
    // A server without rankings has no such button.
    assert!(!open(&b));
    let s = standings(true);
    b.cup_standings(Some(&s), None);
    assert!(open(&b));
    for screen in [[720., 480.], [1280., 720.], [1920., 1080.], [3840., 2160.]] {
        b.resize(screen);
        assert!(b.cup_ranks().is_none());
        hit(&mut b, Button::Ranks(true));
        assert!(b.cup_ranks().is_some());
        let p = b.cup_panel();
        let mut last = p.standing(0);
        for i in 1..=p.rows {
            let r = p.standing(i);
            assert!(r[1] >= last[1] + last[3] - 0.01, "row {i} overlaps");
            last = r;
        }
        assert!(last[1] + last[3] <= p.list[1] + p.list[3] + 0.01);
        press(&mut b, "pagedown");
        assert!(b.cup.first > 0);
        for (button, [x, y, w, h]) in b.cup_buttons() {
            assert_eq!(b.hit([x + w / 2., y + h / 2.]), Hit::Cup(button));
            assert!(inside(b.layout.welcome(), [x + w - 1., y + h - 1.]));
        }
        press(&mut b, "escape");
        assert!(b.cup_ranks().is_none() && b.page == PAGE && b.cup.first == 0);
    }
    hit(&mut b, Button::Ranks(true));
    b.cup_standings(None, None);
    assert!(b.cup_ranks().is_none() && !open(&b));
}
#[test]
fn a_guest_types_a_name_and_somebody_with_an_account_has_one() {
    let none = Snapshot::default();
    let mut b = Browser::new(false);
    b.cup_update(Some(&none));
    b.go(PAGE);
    b.cup_standings(Some(&standings(true)), None);
    hit(&mut b, Button::Ranks(true));
    let kind = |b: &mut Browser, text: &str| {
        b.input(&Event::sample(0, 4, text), "", [0.; 2]);
    };
    hit(&mut b, Button::Name);
    assert_eq!(b.cup.ranks.naming.as_deref(), Some(""));
    for letter in ["S", "k", "!", " ", "y", "e", "\u{e9}", "_"] {
        kind(&mut b, letter);
    }
    kind(&mut b, "123456789");
    assert_eq!(b.cup.ranks.naming.as_deref(), Some("Skye_12345"));
    for _ in 0..6 {
        press(&mut b, "backspace");
    }
    press(&mut b, "return");
    assert_eq!(b.cup.ranks.rename.take().as_deref(), Some("Skye"));
    assert!(b.cup.ranks.naming.is_none());
    hit(&mut b, Button::Name);
    kind(&mut b, "Guest");
    press(&mut b, "return");
    assert!(b.cup.ranks.rename.is_none() && !b.cup.ranks.problem.is_empty());
    press(&mut b, "escape");
    assert!(b.cup.ranks.naming.is_none() && b.cup_ranks().is_some());
    b.cup_standings(Some(&standings(false)), None);
    assert!(b.cup_buttons().iter().all(|x| x.0 != Button::Name));
}
#[test]
fn names_keep_their_digits_only_when_they_are_needed() {
    let mut b = Browser::new(false);
    let named = [
        ("Skye-12345", true, "Skye"),
        ("Lex-11111", false, "Lex-11111"),
        ("Lex-22222", true, "Lex-22222"),
        ("Guest-54321", true, "Guest-54321"),
    ];
    let top: Vec<_> = named.iter().map(|n| entry(1, n.0, n.1)).collect();
    let s = surf_rooms::cup::ladder::Standings {
        top: top.into(),
        ..Default::default()
    };
    b.cup_standings(Some(&std::sync::Arc::new(s)), None);
    for (name, guest, shown) in named {
        assert_eq!(b.ranked_name(&entry(1, name, guest)), shown);
    }
}
