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
    assert!(b.mission_map().is_err());
    let mut m = Map::new("surf_garden");
    m.installed = true;
    b.replace_maps(vec![m]);
    assert_eq!(b.mission_map().err(), Some("Timer unavailable"));
    b.maps[0].timed = vec![(0, 0), (track, 0)];
    assert_eq!(b.mission_map().err(), Some("Room required"));
    b.status = Connection::Online;
    b.go(STORY);
    b.mission_action(Action::Chapter(true), 1);
    assert_eq!(b.mission_map().err(), Some("Chapter locked"));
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
#[test]
fn first_link_retries_and_old_replies_cannot_win() {
    let mut p = Public::default();
    let t = Instant::now();
    let reply = |at, pending, who: &str, score| {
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
    };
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
    for (page, public) in [(STORY, false), (EVENTS, false), (STORY, true)] {
        let b = c.browser.as_mut().unwrap();
        b.go(page);
        if public {
            b.story.public.set("abcdef012345");
            let mut sample = next::story();
            sample.rank = Some(7);
            sample.player = "Rider".into();
            sample.improve("surf_demise", clean(b.story.at, 41.));
            b.story.public.books[0] = sample;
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
