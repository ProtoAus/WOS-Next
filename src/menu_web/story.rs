// SPDX-License-Identifier: GPL-2.0-or-later
//! Fixed hosts, bounded JSON and no account secrets. A public lobby mark is
//! resolved again on refresh: the same installation may just have linked.
use super::{SITE, display_name, get, handle, text};
use crate::console::browser::story::{Book, Chapter, Goal, Leader, Mission, Request, Snapshot};
use std::ffi::{CString, c_char};

#[repr(C)]
struct Target {
    points: u32,
    live: u32,
    label: [u8; 321],
}
#[repr(C)]
struct Level {
    from: u64,
    to: u64,
    number: u32,
    chapter: u32,
    track: u32,
    timed: u32,
    fog: u32,
    earned: u32,
    finished: u32,
    goals: u32,
    map: [u8; 129],
    goal: [Target; 4],
}
#[repr(C)]
struct Group {
    bar: u32,
    title: [u8; 321],
}
#[repr(C)]
struct Rank {
    points: u32,
    who: [u8; 13],
    name: [u8; 321],
}
#[repr(C)]
struct Ladder {
    at: u64,
    pending: u32,
    chapters: u32,
    levels: u32,
    leaders: u32,
    trophies: u32,
    opened: u32,
    rank: u32,
    revision: [u8; 13],
    player: [u8; 321],
    chapter: [Group; 40],
    level: [Level; 200],
    leader: [Rank; 100],
}
unsafe extern "C" {
    fn menu_web_story(
        data: *const u8,
        n: usize,
        list: *const c_char,
        who: *const c_char,
        out: *mut Ladder,
    ) -> i32;
    fn menu_web_mark(data: *const u8, n: usize, who: *mut u8) -> i32;
}
fn resolve(data: &[u8]) -> Result<String, String> {
    let mut who = [0; 13];
    if unsafe { menu_web_mark(data.as_ptr(), data.len(), who.as_mut_ptr()) } == 0 {
        return Err("Invalid mark".into());
    }
    let id = text(&who)?;
    if !id.is_empty() && !handle(id) {
        return Err("Invalid handle".into());
    }
    Ok(id.into())
}
fn parse(data: &[u8], list: &str, who: String) -> Result<Snapshot, String> {
    // Allocate this large plain-C structure directly on the worker heap.
    let mut out = Box::<Ladder>::new_uninit();
    // SAFETY: only integer fields, zero including all absent optional fields.
    let out = unsafe {
        out.as_mut_ptr().write_bytes(0, 1);
        let list = CString::new(list).map_err(|_| "Invalid list")?;
        let viewer = CString::new(&*who).map_err(|_| "Invalid viewer")?;
        if menu_web_story(
            data.as_ptr(),
            data.len(),
            list.as_ptr(),
            viewer.as_ptr(),
            out.as_mut_ptr(),
        ) == 0
        {
            return Err("Invalid WOS ladder".into());
        }
        out.assume_init()
    };
    let revision = text(&out.revision)?;
    if !handle(revision) {
        return Err("Invalid revision".into());
    }
    let mut book = Book {
        trophies: out.trophies as usize,
        rank: (out.rank > 0).then_some(out.rank as usize),
        player: display_name(text(&out.player)?),
        ..Book::default()
    };
    for (i, c) in out.chapter[..out.chapters as usize].iter().enumerate() {
        book.chapters.push(Chapter {
            title: display_name(text(&c.title)?),
            bar: c.bar as usize,
            locked: i >= out.opened.max(1) as usize,
            levels: Vec::new(),
        });
    }
    for l in &out.level[..out.levels as usize] {
        let chapter = &mut book.chapters[l.chapter as usize - 1];
        let mut goals = Vec::new();
        for g in &l.goal[..l.goals as usize] {
            goals.push(Goal {
                points: g.points as usize,
                live: g.live != 0,
                text: display_name(text(&g.label)?),
                under: None,
            });
        }
        chapter.levels.push(Mission {
            number: l.number as usize,
            map: display_name(text(&l.map)?).to_ascii_lowercase(),
            track: l.track as usize,
            timed: l.timed != 0,
            fog: l.fog != 0,
            window: (l.to > l.from).then_some((l.from, l.to)),
            earned: l.earned as usize,
            goals,
            finished: l.finished != 0,
            best: None,
        });
    }
    for r in &out.leader[..out.leaders as usize] {
        let id = text(&r.who)?;
        if !handle(id) {
            return Err("Invalid leader".into());
        }
        book.leaders.push(Leader {
            who: id.into(),
            name: display_name(text(&r.name)?),
            points: r.points as usize,
        });
    }
    Ok(Snapshot {
        book,
        who,
        revision: revision.into(),
        at: out.at,
        pending: out.pending != 0,
    })
}

pub(crate) fn fetch(req: &Request) -> Result<Snapshot, String> {
    let list = ["story", "events"][req.index];
    let id = req.profile.as_str();
    let who = match id.len() {
        0 => String::new(),
        8 if id.bytes().all(|b| b.is_ascii_hexdigit()) => resolve(&get(
            &format!("https://play.proto.bar/api/board?story=me&mark={id}"),
            4096,
        )?)?,
        _ if handle(id) => id.to_owned(),
        _ => return Err("Invalid profile".into()),
    };
    let url = format!("{SITE}/api/story?list={list}&player={who}");
    parse(&get(&url, 512 << 10)?, list, who)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = r#"{"v":1,"rev":"abcdef012345","list":"events","requested_player":"001122334455",
      "player":{"name":"^2Rider","who":"001122334455","opened":1,"rank":17,"trophies":2},
      "at":42,"pending":false,"chapters":[{"title":"January","bar":0}],
      "levels":[{"number":2,"map":"surf_garden","chapter":1,"mode":"maxfog","window":[100,200],
      "track":3,"timed":true,"earned":2,"finished":true,"goals":[{"points":2,"text":"Finish bonus 3","live":true}]}],
      "leaders":[{"who":"001122334455","name":"^2Rider","trophies":2}]}"#;
    #[test]
    #[ignore = "opt-in HTTPS; anonymous WOS ladders only"]
    fn public_mission_smoke() {
        let p = crate::console::browser::story::Public::default();
        for index in [0, 1] {
            let snapshot = fetch(&p.request(index, std::time::Instant::now()).unwrap()).unwrap();
            let book = snapshot.book;
            assert!(book.player.is_empty());
            let levels = book.chapters.iter().map(|c| c.levels.len()).sum::<usize>();
            assert!(levels > 0);
            eprintln!(
                "{index}: {} chapters, {levels} missions, {} standings",
                book.chapters.len(),
                book.leaders.len()
            );
        }
    }
    #[test]
    #[ignore = "reads the original public Story standings and one listed public profile"]
    fn public_profile_smoke() {
        let mut p = crate::console::browser::story::Public::default();
        let request = || std::time::Instant::now();
        let standings = fetch(&p.request(0, request()).unwrap()).unwrap();
        let handle = &standings.book.leaders.first().expect("no standings").who;
        p.set(handle);
        std::thread::sleep(std::time::Duration::from_secs(1));
        let result = fetch(&p.request(0, request()).unwrap()).unwrap();
        assert!(!result.book.player.is_empty());
        assert!(!result.book.chapters.is_empty());
    }
    #[test]
    fn bounded_atomic_public_story_response() {
        let read = |s: &str| parse(s.as_bytes(), "events", "001122334455".into());
        let snapshot = read(SAMPLE).unwrap();
        assert_eq!(snapshot.book.player, "Rider");
        let m = snapshot.book.mission().unwrap();
        assert_eq!(
            (m.number, m.track, m.earned, m.window),
            (2, 3, 2, Some((100, 200)))
        );
        assert!(m.fog && m.goals[0].live && m.finished);
        assert_eq!(snapshot.book.rank, Some(17));
        assert_eq!(snapshot.book.leaders[0].name, "Rider");
        for (key, bad) in [
            ("events", "story"),
            ("001122334455", "001122334456"),
            ("[100,200]", "[200,100]"),
            ("\"earned\":2", "\"earned\":5"),
            ("\"chapter\":1", "\"chapter\":0"),
            ("true", "1"),
            ("Rider", r"Ri\u0000der"),
        ] {
            assert!(read(&SAMPLE.replacen(key, bad, 1)).is_err(), "{key}");
        }
        assert!(read(&format!("{SAMPLE}garbage")).is_err());
        assert_eq!(resolve(br#"{"v":1,"who":""}"#).unwrap(), "");
        assert!(resolve(br#"{"v":1,"who":"001122;34455"}"#).is_err());
    }
}
