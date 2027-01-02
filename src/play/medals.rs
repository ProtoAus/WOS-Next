// SPDX-License-Identifier: GPL-2.0-or-later
//! Story and Events medals from the times saved on this computer. The ladder
//! says what a mission wants, the own clean runs say whether it was done. What
//! the official profile holds stays; whichever is more counts.
use super::record::file::Run;
use crate::course::Kind;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant, SystemTime},
};

/// The best clean time of a whole main or bonus, by map and track.
pub type Best = HashMap<(String, usize), f64>;

/// What one goal asks of a time. Anything else only the WOS server can tell.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wanted {
    Finish,
    Below(f64),
}

/// The ladder is published for people to read: "Complete the map", "Finish
/// bonus 2", "Sub 1:45.346".
fn wanted(goal: &str) -> Option<Wanted> {
    let goal = goal.trim();
    if goal == "Complete the map" {
        return Some(Wanted::Finish);
    }
    if let Some(n) = goal.strip_prefix("Finish bonus ") {
        return n.parse::<u32>().ok().map(|_| Wanted::Finish);
    }
    let clock = goal.strip_prefix("Sub ")?;
    let mut seconds = 0.;
    let parts = clock.split(':').collect::<Vec<_>>();
    if parts.len() > 3 {
        return None;
    }
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let plain = |b: u8| b.is_ascii_digit() || last && b == b'.';
        if part.is_empty() || !part.bytes().all(plain) {
            return None;
        }
        seconds = seconds * 60. + part.parse::<f64>().ok()?;
    }
    Some(Wanted::Below(seconds))
}

/// Whether this time reaches the goal. Milliseconds as on the board.
pub fn reached(goal: &str, seconds: f64) -> bool {
    match wanted(goal) {
        Some(Wanted::Finish) => true,
        Some(Wanted::Below(limit)) => (seconds * 1000.).round() < (limit * 1000.).round(),
        None => false,
    }
}

struct Level {
    /// As the ladder writes it.
    key: String,
    /// As the folder is called.
    map: String,
    /// 0 when it is not installed any more: then every run of it counts.
    bytes: u64,
}
type Folder = (SystemTime, u64, Vec<(usize, f64)>);

/// Reads the run folders in the background, and only those that changed.
#[derive(Default)]
pub struct Shelf {
    seen: HashMap<PathBuf, Folder>,
    work: Option<Receiver<(HashMap<PathBuf, Folder>, Best)>>,
    next: Option<Instant>,
    pub best: Best,
}
const AGAIN: Duration = Duration::from_secs(3);

fn folder(dir: &Path, map: &str, bytes: u64) -> Vec<(usize, f64)> {
    let mut best = HashMap::<usize, f64>::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "run") {
            continue;
        }
        let Ok((run, _)) = Run::head(&path) else {
            continue;
        };
        // Another version of the map leads through other walls.
        if !run.map.eq_ignore_ascii_case(map) || bytes != 0 && run.start.map_bytes != bytes {
            continue;
        }
        let whole = run
            .time
            .into_iter()
            .chain(run.splits.iter().map(|s| s.time));
        for t in whole.filter(|t| t.leg.1 == 0 && t.kind == Kind::Clean) {
            let old = best.entry(t.leg.0).or_insert(t.seconds);
            *old = old.min(t.seconds);
        }
    }
    best.into_iter().collect()
}

fn scan(
    root: &Path,
    maps: &[Level],
    mut seen: HashMap<PathBuf, Folder>,
) -> (HashMap<PathBuf, Folder>, Best) {
    let mut best = Best::new();
    for Level { key, map, bytes } in maps {
        for dir in [root.join(map), root.join("local").join(map)] {
            let Ok(changed) = fs::metadata(&dir).and_then(|m| m.modified()) else {
                seen.remove(&dir);
                continue;
            };
            let fresh = |f: &&Folder| f.0 == changed && f.1 == *bytes;
            let times = match seen.get(&dir).filter(fresh) {
                Some(known) => known.2.clone(),
                None => folder(&dir, map, *bytes),
            };
            for (track, seconds) in &times {
                let old = best.entry((key.clone(), *track)).or_insert(*seconds);
                *old = old.min(*seconds);
            }
            seen.insert(dir, (changed, *bytes, times));
        }
    }
    (seen, best)
}

impl Shelf {
    /// True when there are other times than before.
    pub fn frame(&mut self, now: Instant, maps: impl FnOnce() -> Vec<String>) -> bool {
        if let Some(work) = &self.work {
            let Ok((seen, best)) = work.try_recv() else {
                return false;
            };
            self.work = None;
            self.seen = seen;
            self.next = Some(now + AGAIN);
            let other = best != self.best;
            self.best = best;
            return other;
        }
        if self.next.is_some_and(|at| now < at) {
            return false;
        }
        let maps = maps();
        if maps.is_empty() {
            return false;
        }
        let seen = std::mem::take(&mut self.seen);
        let (done, work) = channel();
        std::thread::spawn(move || {
            let installed = crate::maps::catalog().unwrap_or_default();
            let installed = installed
                .iter()
                .map(|(id, path)| (id.to_ascii_lowercase(), (id, path)))
                .collect::<HashMap<_, _>>();
            let level = |key: String| match installed.get(&key) {
                Some((id, path)) => Level {
                    map: (*id).clone(),
                    bytes: fs::metadata(path).map_or(0, |m| m.len()),
                    key,
                },
                None => Level {
                    map: key.clone(),
                    bytes: 0,
                    key,
                },
            };
            let maps = maps.into_iter().map(level).collect::<Vec<_>>();
            let _ = done.send(scan(Path::new("runs"), &maps, seen));
        });
        self.work = Some(work);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_goals_are_understood_and_others_left_alone() {
        assert!(reached("Complete the map", 9999.));
        assert!(reached("Finish bonus 4", 1.));
        assert!(reached("Sub 1:45.346", 105.345));
        assert!(!reached("Sub 1:45.346", 105.346));
        assert!(!reached("Sub 1:45.346", 105.3461));
        assert!(reached("Sub 1:00:00", 3599.99));
        assert!(reached("Sub 44.5", 44.49));
        for other in [
            "Max fog is not checked yet; finish only",
            "Beat it W-only",
            "First try every stage",
            "Reach the final ramp of bonus 2",
            "Finish bonus x",
            "Sub ",
            "Sub 1:-5",
            "Sub 1.5:20",
            "Sub nan",
            "",
        ] {
            assert!(!reached(other, 0.1), "{other}");
        }
    }
    #[test]
    fn only_clean_whole_runs_of_this_build_count() {
        let root = std::env::temp_dir().join(format!("wos-medals-{}", std::process::id()));
        let dir = root.join("local/surf_a");
        fs::create_dir_all(&dir).unwrap();
        let put = |n: u32, leg, kind, seconds, bytes| {
            let mut run = crate::play::board::tests::run(5, seconds, kind);
            run.map = "surf_a".into();
            run.start.map_bytes = bytes;
            run.start.attempt = crate::course::Attempt::parse("armed 0 0 0 0 0 0 held 0 - -");
            run.start.carried = Some([0.; 14]);
            let time = run.time.as_mut().unwrap();
            time.leg = leg;
            let path = dir.join(format!("{n}-main-.run"));
            run.write(&path).unwrap();
            Run::head(&path).unwrap();
        };
        put(1, (0, 0), Kind::Clean, 50., 7);
        put(2, (0, 0), Kind::Clean, 40., 7);
        put(3, (0, 0), Kind::Segmented, 30., 7);
        put(4, (0, 2), Kind::Clean, 5., 7);
        put(5, (0, 0), Kind::Clean, 20., 8);
        put(6, (2, 0), Kind::Clean, 12., 7);
        fs::write(dir.join("7-main-.run"), b"cut").unwrap();
        let level = |map: &str, bytes| Level {
            key: map.into(),
            map: map.into(),
            bytes,
        };
        let maps = [level("surf_a", 7), level("surf_none", 0)];
        let (seen, best) = scan(&root, &maps, HashMap::new());
        assert_eq!(best.len(), 2);
        assert_eq!(best[&("surf_a".into(), 0)], 40.);
        assert_eq!(best[&("surf_a".into(), 2)], 12.);
        let (_, again) = scan(&root, &maps, seen);
        assert_eq!(again, best);
        fs::remove_dir_all(root).unwrap();
    }
}
