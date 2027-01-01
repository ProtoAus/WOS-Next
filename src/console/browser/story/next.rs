// SPDX-License-Identifier: GPL-2.0-or-later
//! The Next ladder is for this installation, not a claim on a public account.
//! Run headers are the save file. Merge the scan and live finishes by minimum,
//! never by replacing the book or incrementing a trophy counter.
use super::{Book, Chapter, Goal, Mission};
use crate::{
    course::Kind,
    play::{board, record::file::Time},
};

use board::WEEK;

// Main course, silver and gold (exclusive milliseconds). Keep the WOS goals
// for shared maps. Boreas, Null and Anubis silver are Next targets (the old
// Anubis list used the very same cut for silver and gold).
const COURSES: [(&str, u64, u64); 6] = [
    ("surf_demise", 44_821, 39_271),
    ("surf_boreas", 90_000, 60_000),
    ("surf_garden", 139_606, 89_851),
    ("surf_null", 600_000, 300_000),
    ("surf_tensor2", 2_790_041, 1_625_371),
    ("surf_anubis", 3_600_000, 2_807_910),
];

fn level(number: usize, (map, silver, gold): (&str, u64, u64), track: usize) -> Mission {
    let timed = |points, ms| Goal {
        points,
        text: format!(
            "Under {}:{:02}.{:03}",
            ms / 60000,
            ms / 1000 % 60,
            ms % 1000
        ),
        under: Some(ms),
        live: true,
    };
    Mission {
        number,
        map: map.into(),
        track,
        timed: true,
        goals: vec![
            Goal {
                points: 1,
                text: if track == 0 {
                    "Finish main".into()
                } else {
                    format!("Finish bonus {track}")
                },
                live: true,
                under: None,
            },
            timed(2, silver),
            timed(3, gold),
        ],
        ..Mission::default()
    }
}

pub fn story() -> Book {
    let mut book = Book::default();
    for (i, title) in ["First lines", "Distance", "Endurance"]
        .into_iter()
        .enumerate()
    {
        book.chapters.push(Chapter {
            title: title.into(),
            bar: i * 2,
            locked: i > 0,
            levels: (2 * i..2 * i + 2)
                .map(|n| level(n + 1, COURSES[n], 0))
                .collect(),
        });
    }
    book
}

pub fn events(start: u64) -> Book {
    let round = (start / WEEK) as usize;
    let mut levels = vec![level(1, COURSES[round % COURSES.len()], 0)];
    for (map, bonuses) in [("surf_garden", 3), ("surf_tensor2", 6), ("surf_anubis", 9)] {
        levels.push(level(
            levels.len() + 1,
            (map, 180_000, 60_000),
            1 + round % bonuses,
        ));
    }
    for m in &mut levels {
        m.window = Some((start, start + WEEK));
    }
    Book {
        chapters: vec![Chapter {
            title: "Weekly circuit".into(),
            bar: 0,
            locked: false,
            levels,
        }],
        ..Book::default()
    }
}

// The total already includes this mission's previous medal. Apply only
// the gain, including when the best time changes but the medal doesn't.
fn updated_total(total: usize, previous: usize, earned: usize) -> usize {
    total + (earned - previous)
}

impl Book {
    pub(super) fn improve(&mut self, map: &str, t: Time) -> bool {
        if t.kind != Kind::Clean
            || t.segments != 1
            || t.leg.1 != 0
            || !(0.0..1e7).contains(&t.seconds)
        {
            return false;
        }
        let ms = (t.seconds * 1000.).round() as u64;
        let Some(m) = self
            .chapters
            .iter_mut()
            .flat_map(|c| &mut c.levels)
            .find(|m| m.map == map && t.leg.0 == m.track && m.active(t.at))
        else {
            return false;
        };
        if ms == 0 || m.best.is_some_and(|old| old <= ms) {
            return false;
        }
        m.best = Some(ms);
        m.finished = true;
        let before = m.earned;
        m.earned = m
            .goals
            .iter()
            .filter(|g| g.under.is_none_or(|cut| ms < cut))
            .map(|g| g.points)
            .max()
            .unwrap_or(0);
        self.trophies = updated_total(self.trophies, before, m.earned);
        for c in &mut self.chapters {
            c.locked = self.trophies < c.bar;
        }
        true
    }
}

pub struct History {
    pub week: u64,
    pub times: Vec<(String, Time)>,
}

// Off the render thread. Send at most one time for each mission, even on a
// machine with years of recordings. Never walk a map supplied by a website.
pub fn history(week: u64) -> History {
    let mut best = std::collections::BTreeMap::new();
    for (map, ..) in COURSES {
        board::course_times(map, |time| {
            if time.kind != Kind::Clean
                || time.leg.1 != 0
                || time.segments != 1
                || time.seconds < 0.0005
                || time.leg.0 > 9
            {
                return;
            }
            let in_week = board::in_window(time.at, week, week + WEEK);
            if !in_week && time.leg.0 != 0 {
                return;
            }
            let old = best.entry((map, time.leg.0, in_week)).or_insert(time);
            if time.seconds < old.seconds {
                *old = time;
            }
        });
    }
    History {
        week,
        times: best
            .into_iter()
            .map(|((m, ..), t)| (m.to_owned(), t))
            .collect(),
    }
}
