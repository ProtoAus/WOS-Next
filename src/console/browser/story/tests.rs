// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::{console::Console, course::Kind, play::board::WEEK, video::Event};

fn clean(at: u64, seconds: f64) -> Time {
    Time {
        leg: (0, 0),
        at,
        seconds,
        segments: 1,
        kind: Kind::Clean,
    }
}
fn middle([x, y, w, h]: Rect) -> [f32; 2] {
    [x + w / 2., y + h / 2.]
}

#[test]
fn a_finish_beats_the_initial_scan_and_a_profile_change() {
    let mut b = Browser::new(false);
    b.go(STORY);
    let at = b.story.at;
    let first = clean(at, 44.821);
    for t in [
        Time {
            leg: (0, 1),
            ..first
        },
        Time {
            leg: (1, 0),
            ..first
        },
        Time {
            kind: Kind::Practice,
            ..first
        },
        Time {
            kind: Kind::Segmented,
            ..first
        },
    ] {
        b.mission_finish("surf_demise", t);
    }
    assert_eq!(b.book().trophies, 0);
    let rev = b.revision;
    assert!(
        b.mission_finish("surf_demise", first)
            .unwrap()
            .contains("Bronze")
    );
    assert_ne!(b.revision, rev);
    assert!(b.book().chapters[1].locked);
    b.story.public.set("AAAABBBB");
    b.mission_finish("surf_demise", clean(at, 39.271));
    assert_eq!(b.book().trophies, 2);
    assert!(!b.book().chapters[1].locked);
    b.story.merge(History {
        week: week_start(at),
        times: vec![("surf_demise".into(), first)],
    });
    b.mission_finish("surf_demise", clean(at, 39.270));
    assert!(b.mission_finish("surf_demise", first).is_none());
    assert_eq!(b.book().mission().unwrap().best, Some(39270));
    assert_eq!(b.book().trophies, 3);
    assert_eq!(b.story.public.books[0].trophies, 0);
}

#[test]
fn a_week_crossing_does_not_reset_story_or_import_last_week() {
    let mut b = Browser::new(false);
    let week = week_start(b.story.at);
    b.go(EVENTS);
    let event = b.book().mission().unwrap();
    let map = event.map.clone();
    assert!(!event.active(week - 1));
    assert!(event.active(week));
    assert!(event.active(week + WEEK - 1));
    assert!(!event.active(week + WEEK));
    let main = clean(week + 10, 2.);
    b.mission_finish(&map, main);
    assert_eq!(b.book().trophies, 3);
    b.mission_action(Action::Level(1), 1);
    let track = b.book().mission().unwrap().track;
    b.mission_finish(
        "surf_garden",
        Time {
            leg: (track, 0),
            ..main
        },
    );
    assert_eq!(b.book().trophies, 6);
    b.story.advance(week + WEEK);
    b.story.merge(History {
        week,
        times: vec![(map, main)],
    });
    assert_eq!(b.book().trophies, 0);
    b.go(STORY);
    assert_eq!(b.book().trophies, 3);
}

#[test]
fn only_installed_open_timed_routes_take_the_normal_room_path() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(false);
    b.go(EVENTS);
    b.mission_action(Action::Level(1), 1);
    let track = b.book().mission().unwrap().track;
    assert!(b.mission_map(false).is_err());
    let mut m = Map::new("surf_garden");
    m.installed = true;
    b.replace_maps(vec![m]);
    assert_eq!(b.mission_map(false).err(), Some("Timer unavailable"));
    b.maps[0].timed = vec![(0, 0), (track, 0)];
    assert_eq!(b.mission_map(false).unwrap().id, "surf_garden");
    assert_eq!(b.mission_map(true).err(), Some("Room required"));
    b.status = Connection::Connecting;
    assert_eq!(b.mission_map(false).err(), Some("Connecting..."));
    b.status = Connection::Disconnected;
    assert_eq!(b.mission_map(false).err(), Some("Reconnect  F6"));
    b.status = Connection::Online;
    b.go(STORY);
    b.mission_action(Action::Chapter(true), 1);
    assert_eq!(b.mission_map(false).err(), Some("Chapter locked"));
    b.go(EVENTS);
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    let enter = Event::sample(0, 2, "return");
    c.browser_event(&enter, "return");
    assert_eq!(c.actions.pop_front().unwrap(), "map surf_garden");
    c.load_failed("BSP rejected");
    c.enter_level("surf_garden", true);
    assert!(c.actions.is_empty(), "failed switch cannot arm a later map");
    c.enter_level("surf_demise", true);
    c.browser_event(&enter, "return");
    c.enter_level("surf_garden", true);
    assert_eq!(c.actions.pop_front().unwrap(), format!("bonus {track}"));
    c.browser_event(&enter, "return");
    assert_eq!(c.actions.pop_front().unwrap(), format!("bonus {track}"));
    assert!(c.actions.is_empty());
}

#[test]
fn previous_wos_profile_uses_only_a_public_board_handle() {
    let mut b = Browser::new(false);
    b.go(STORY);
    b.mission_action(Action::Source(true), 1);
    assert!(!b.story.wos);
    b.story.allow_public = true;
    b.mission_action(Action::Source(true), 1);
    assert!(b.story.wos && !b.web);
    assert_eq!(
        b.hit(middle(b.layout.roster)),
        Hit::Mission(Action::OpenBoard)
    );
    b.mission_action(Action::Edit, 1);
    for bad in [
        "https://other.invalid/#p=123456789abc",
        "https://proto.bar/ftesurf/board/link?k=not-a-handle",
        "https://proto.bar/ftesurf/board/#p=123456789abc&private=1",
        "76561199999999999",
    ] {
        b.mission_text(bad);
        assert!(b.story.draft.is_empty());
    }
    b.mission_text("https://proto.bar/ftesurf/board/#p=ABcd12340000&cm=map&ct=4&cs=wos");
    assert_eq!(b.story.draft, "abcd12340000");
    let mut c = Console::new("", false);
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    c.browser_event(&Event::sample(2, 2, "return"), "return");
    assert_eq!(
        c.browser.as_ref().unwrap().story.public.profile,
        "abcd12340000"
    );
    assert!(c.dirty);
}

#[test]
fn offline_missions_recheck_the_window_and_start_the_selected_track() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(false);
    b.go(EVENTS);
    b.mission_action(Action::Level(1), 1);
    let track = b.book().mission().unwrap().track;
    let mut m = Map::new("surf_garden");
    m.installed = true;
    m.timed = vec![(0, 0), (track, 0)];
    b.replace_maps(vec![m]);
    let now = b.story.at;
    b.story.at += WEEK;
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    let enter = Event::sample(0, 2, "return");
    c.browser_event(&enter, "return");
    assert!(c.actions.is_empty() && c.picker.open);
    c.browser.as_mut().unwrap().story.at = now;
    c.browser_event(&enter, "return");
    assert_eq!(c.actions.pop_front().unwrap(), "map surf_garden");
    assert!(!c.picker.open);
    c.enter_level("surf_garden", true);
    assert_eq!(c.actions.pop_front().unwrap(), format!("bonus {track}"));
}

#[test]
fn bookmark_uses_only_public_ids_and_resets_both_views() {
    let mut c = Console::new("", false);
    let mut b = Browser::new(true);
    b.go(STORY);
    b.story.wos = true;
    b.story.editing = true;
    b.story.draft = "A0BC1DEF".into();
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    c.browser_event(&Event::sample(1, 2, "return"), "return");
    let b = c.browser.as_mut().unwrap();
    assert_eq!(b.story.public.profile, "a0bc1def");
    assert!(!b.story.editing);
    b.story.public.books[0].leaders.push(Leader {
        name: "Sky".into(),
        who: "abc000abc000".into(),
        points: 5,
    });
    b.mission_action(Action::Leader(0), 1);
    assert_eq!(b.story.public.profile, "abc000abc000");
    assert!(b.story.public.visiting());
    b.mission_action(Action::Clear, 1);
    assert_eq!(b.story.public.profile, "a0bc1def");
    b.story.public.books[1].trophies = 9;
    c.run("seta wos_profile ridername");
    assert_eq!(c.browser.as_ref().unwrap().story.public.profile, "a0bc1def");
    c.run("seta wos_profile 0123456789ab");
    let b = c.browser.as_ref().unwrap();
    assert_eq!(b.story.public.profile, "0123456789ab");
    assert_eq!(b.story.public.books[1].trophies, 0);
    c.run("seta wos_profile \"\"");
    assert!(c.browser.as_ref().unwrap().story.public.profile.is_empty());
}

#[test]
fn published_missions_and_account_never_substitute_the_local_list() {
    let mut b = Browser::new(false);
    b.story.allow_public = true;
    b.story.public.set("abcdef123456");
    for page in [STORY, EVENTS] {
        b.go(page);
        assert!(b.story.wos && b.book().chapters.is_empty());
        b.story.public.view("001122334455");
        b.go(super::super::ACCOUNT);
        assert_eq!(b.story.public.profile, "abcdef123456");
        for screen in [[720., 480.], [1920., 1080.]] {
            b.resize(screen);
            assert_eq!(
                b.hit(middle(b.progress_panel(page - STORY))),
                Hit::Page(page)
            );
        }
    }
}
#[test]
fn tab_hits_drawer_and_text_do_not_fall_through_to_maps() {
    let mut b = Browser::new(true);
    for screen in [[720., 480.], [1280., 720.], [1920., 1200.], [3840., 2160.]] {
        b.resize(screen);
        for page in [STORY, EVENTS] {
            b.go(page);
            b.act(Hit::Mission(Action::Source(false)), 1);
            assert_eq!(b.hit(middle(b.layout.play)), Hit::Load);
            assert_eq!(
                b.hit(middle(row(b.layout.list, 0, b.layout.rows))),
                Hit::Mission(Action::Level(0))
            );
            assert_eq!(
                b.hit(middle(b.chapter_control(true))),
                Hit::Mission(Action::Chapter(true))
            );
            let hit = b.hit(middle(part(b.layout.find, 1, 2)));
            b.act(hit, 1);
            assert!(b.story.wos);
            assert_eq!(b.hit(middle(b.layout.play)), Hit::Mission(Action::Edit));
            b.act(Hit::Mission(Action::Edit), 1);
            b.input(&Event::sample(1, 4, "a0123456"), "", [0.; 2]);
            assert_eq!(b.story.draft, "a0123456");
            b.mission_key("escape", false, false);
            assert!(b.query.is_empty());
            assert_eq!(b.page, page);
            if b.layout.small {
                b.act(Hit::Players, 1);
                assert!(b.drawer());
                assert_ne!(b.hit(middle(b.layout.play)), Hit::Mission(Action::Edit));
                b.act(Hit::Players, 1);
            }
        }
    }
}

#[cfg(feature = "menu-web")]
fn reply(at: u64, pending: bool, who: &str, score: usize) -> Result<Snapshot, String> {
    Ok(Snapshot {
        at,
        pending,
        who: who.into(),
        revision: "a".into(),
        book: Book {
            trophies: score,
            player: who.into(),
            ..Book::default()
        },
    })
}

#[cfg(feature = "menu-web")]
#[test]
fn placement_follows_the_exact_public_mission_and_profile() {
    let mut p = Public::default();
    let now = Instant::now();
    let who = "aaaabbbbcccc";
    p.set(who);
    let mut result = reply(1, false, who, 4).unwrap();
    result.book = next::story();
    result.book.player = "Player".into();
    p.accept(p.request(0, now).unwrap(), Ok(result), now, 2);
    let key = p.placement(0).unwrap();
    p.books[0].select(1, 2);
    p.placed(key, Ok(Some((42, 43123))));
    assert!(p.map_result(0).is_none());
    let next = p.placement(0).unwrap();
    p.books[0].select(0, 2);
    assert!(p.map_result(0).unwrap().contains("#42"));
    assert!(p.placement(0).is_none());
    p.set("ccccbbbbaaaa");
    p.placed(next, Ok(Some((7, 12345))));
    assert!(p.map_result(0).is_none());
}

#[cfg(feature = "menu-web")]
#[test]
fn first_link_retries_and_old_replies_cannot_win() {
    let mut p = Public::default();
    let t = Instant::now();
    let guest = p.request(0, t).unwrap();
    p.set("aaaaaaaa");
    p.accept(guest, reply(999, false, "", 0), t, 2);
    p.accept(p.request(0, t).unwrap(), reply(1, false, "", 0), t, 2);
    assert!(p.request(0, t).is_none());
    let linked = t + Duration::from_secs(2);
    let req = p.request(0, linked).unwrap();
    let who = "aa00aa00aa00";
    p.accept(req, reply(2, false, who, 3), linked, 2);
    assert_eq!(p.books[0].trophies, 3);
    p.refresh();
    p.accept(p.request(0, t).unwrap(), reply(3, true, who, 0), t, 2);
    assert_eq!(p.books[0].trophies, 3);
    let later = p.request(0, linked).unwrap();
    p.refresh();
    p.accept(later, reply(3, false, who, 1), linked, 2);
    assert_eq!(p.books[0].trophies, 3);
    let req = p.request(0, linked).unwrap();
    p.set("bbbbbbbb");
    p.accept(req, reply(5, false, who, 9), linked, 2);
    assert!(p.books[0].player.is_empty());
    assert!(p.request(0, linked).is_some());
    assert!(p.request(1, linked).is_some());
}

#[cfg(feature = "menu-web")]
#[test]
fn cross_tab_link_changes_protect_the_newer_rider() {
    const A: &str = "aaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbb";
    let now = Instant::now();
    // Include Rattle's counterexample: Events at 1, Story at 2, Events
    // never loaded. Exercise both directions with a single serial worker.
    for other in [0, 1] {
        let here = 1 - other;
        for first in [1, 2, 3, 1_800_000_000, i64::MAX as u64] {
            for at in [1, 2, 3, 1_800_000_000, i64::MAX as u64] {
                for old in [A, B] {
                    for who in ["", A, B] {
                        let mut p = Public::default();
                        p.set("1234abcd");
                        p.accept(
                            p.request(other, now).unwrap(),
                            reply(first, false, old, 7),
                            now,
                            8,
                        );
                        let score = if who.is_empty() { 0 } else { 4 };
                        p.accept(
                            p.request(here, now).unwrap(),
                            reply(at, false, who, score),
                            now,
                            8,
                        );
                        let (left, right) = (&p.books[other], &p.books[here]);
                        if old == who {
                            assert_eq!((left.trophies, right.trophies), (7, 4));
                        } else if at < first {
                            assert_eq!((left.trophies, right.trophies), (7, 0));
                            assert_eq!(left.player, old);
                            assert!(right.player.is_empty());
                            assert!(p.request(here, now).is_none());
                            let later = now + Duration::from_secs(2);
                            let retry = p.request(here, later).unwrap();
                            p.accept(retry, reply(first + 1, false, who, score), later, 8);
                            assert!(p.books[other].player.is_empty());
                            assert_eq!(p.books[here].player, who);
                        } else {
                            assert_eq!((left.trophies, right.trophies), (0, score));
                            assert!(left.player.is_empty());
                            assert_eq!(right.player, who);
                            assert!(p.request(other, now).is_some());
                        }
                    }
                }
            }
        }
    }
}

#[cfg(feature = "menu-web")]
#[test]
fn first_resolution_wakes_an_unlinked_tab_and_restarts_pending_backoff() {
    for here in [0, 1] {
        let other = 1 - here;
        for pending in [false, true] {
            let mut p = Public::default();
            let mut now = Instant::now();
            p.set("1234abcd");
            for delay in [2, 4, 8, 16, 32] {
                p.accept(
                    p.request(here, now).unwrap(),
                    reply(1, false, "", 0),
                    now,
                    8,
                );
                now += Duration::from_secs(delay);
            }
            p.accept(
                p.request(other, now).unwrap(),
                reply(2, false, "", 0),
                now,
                8,
            );
            assert!(p.request(other, now).is_none());
            // A link is resolved separately from the ladder calculation.
            // The unlinked other tab must not block the first valid profile.
            let who = "aaaaaaaaaaaa";
            let mut snapshot = reply(1, pending, who, 0).unwrap();
            if !pending {
                snapshot.book.player.clear();
            }
            p.accept(p.request(here, now).unwrap(), Ok(snapshot), now, 8);
            assert!(p.request(other, now).is_some());
            assert!(p.request(here, now).is_none());
            let later = now + Duration::from_secs(2);
            let retry = p
                .request(here, later)
                .expect("new link should retry in two seconds");
            p.accept(retry, reply(3, false, who, 5), later, 8);
            assert_eq!(p.books[here].trophies, 5);
            assert!(p.status[here].is_empty());
        }
    }
}

#[test]
fn local_trophies_count_each_best_medal_once_at_every_cut() {
    let at = now();
    let run = |ms: u64| clean(at, ms as f64 / 1000.);
    for mut book in [next::story(), next::events(week_start(at))] {
        // Use the actual catalogue cuts and routes, including event bonuses.
        let goals: Vec<_> = book
            .chapters
            .iter()
            .flat_map(|c| &c.levels)
            .map(|m| {
                (
                    m.map.clone(),
                    m.track,
                    m.goals[1].under.unwrap(),
                    m.goals[2].under.unwrap(),
                )
            })
            .collect();
        assert!(
            goals.len() <= 6,
            "update the trophy contract if the local ladder grows"
        );
        for (i, (map, track, silver, gold)) in goals.iter().enumerate() {
            let mut finish = |ms, points, improved| {
                let time = Time {
                    leg: (*track, 0),
                    ..run(ms)
                };
                assert_eq!(book.improve(map, time), improved);
                assert_eq!(book.trophies, 3 * i + points);
                assert_eq!(
                    book.trophies,
                    book.chapters
                        .iter()
                        .flat_map(|c| &c.levels)
                        .map(|m| m.earned)
                        .sum()
                );
                assert!(
                    book.chapters
                        .iter()
                        .all(|c| c.locked == (book.trophies < c.bar))
                );
            };
            finish(*silver, 1, true);
            finish(silver - 1, 2, true);
            finish(*gold, 2, true);
            finish(gold - 1, 3, true);
            finish(gold - 1, 3, false);
            finish(*silver, 3, false);
        }
    }
}

#[test]
#[ignore = "local pinned timer documents"]
fn mission_routes_have_timers() {
    let maps = super::super::catalogue::load(None).unwrap();
    let mut b = Browser::new(false);
    b.replace_maps(maps);
    for i in 0..18 {
        for book in [
            next::story(),
            next::events(week_start(b.story.at) + i * WEEK),
        ] {
            for m in book.chapters.iter().flat_map(|c| &c.levels) {
                let map = b.course_map(m).unwrap();
                assert!(
                    map.timed.contains(&(m.track, 0)),
                    "{} track {} missing: {:?}",
                    m.map,
                    m.track,
                    map.timed
                );
            }
        }
    }
}

#[test]
#[ignore = "requires a private SDL/Vulkan screen, writes to owned TMPDIR"]
fn mission_pixels() {
    use crate::{
        play::Game,
        scene::Scene,
        telemetry::Telemetry,
        ui::Ui,
        video::{Video, View},
    };
    let mut scene = Scene::menu();
    let mut c = Console::new("", false);
    let mut gpu = Video::new(&mut scene, false, 1, false, false, 0, false).unwrap();
    let mut ui = Ui::new(std::mem::take(&mut gpu.glyphs));
    let screen = gpu.canvas();
    ui.resize(screen);
    c.resize(screen);
    let g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    let mut b = Browser::new(false);
    b.resize(screen);
    b.replace_maps(super::super::catalogue::load(None).unwrap());
    b.status = Connection::Online;
    b.story.loading = false;
    b.mission_finish("surf_demise", clean(b.story.at, 40.));
    c.browser = Some(Box::new(b));
    c.picker.open = true;
    let stats = Telemetry::default();
    for (page, public) in [
        (STORY, false),
        (EVENTS, false),
        (STORY, true),
        (super::super::ACCOUNT, true),
    ] {
        let b = c.browser.as_mut().unwrap();
        b.go(page);
        if public {
            b.story.public.set("abcdef012345");
            let mut sample = next::story();
            sample.rank = Some(7);
            sample.player = "Rider".into();
            sample.improve("surf_demise", clean(b.story.at, 41.));
            b.story.public.books[0] = sample;
            b.story.public.books[1] = next::events(week_start(b.story.at));
            b.story.public.books[1].player = "Rider".into();
            b.account.enabled = true;
            b.story.wos = true;
        }
        if page == EVENTS {
            b.move_mission(1);
        }
        let view = View {
            fov: 90.,
            ..Default::default()
        };
        let file = format!("wosnext-{}-mission-{page}-{public}.png", std::process::id());
        let path = std::env::temp_dir().join(file);
        assert!(!path.try_exists().unwrap());
        eprintln!("rendering {}", path.display());
        let mut rendered = false;
        for _ in 0..10 {
            ui.verts.clear();
            ui.foreground(&c, &g, 0., &stats);
            if gpu
                .render(
                    &Default::default(),
                    &mut scene,
                    &view,
                    &ui.verts,
                    path.to_str(),
                    None,
                )
                .unwrap()
            {
                rendered = true;
                break;
            }
        }
        assert!(rendered);
        let start = Instant::now();
        for _ in 0..1000 {
            ui.verts.clear();
            ui.foreground(&c, &g, 0., &stats);
        }
        eprintln!(
            "{page}: 1000 cached draws in {:?}; {} quads",
            start.elapsed(),
            ui.verts.len()
        );
    }
}
