// SPDX-License-Identifier: GPL-2.0-or-later
use super::{File, NEWEST, Source, Times, ours, read, rows, surplus};
use crate::{
    course::Kind,
    play::record::file::{Item, Run, Split, Time},
};
use std::path::PathBuf;

pub(crate) fn run(at: u64, seconds: f64, kind: Kind) -> Run {
    let time = |leg, seconds| Time {
        leg,
        kind,
        segments: if kind == Kind::Clean { 1 } else { 3 },
        seconds,
        at,
    };
    let mut run = Run {
        map: "surf_test".into(),
        player: format!("P{at}"),
        time: Some(time((0, 0), seconds)),
        splits: vec![Split {
            time: time((0, 1), seconds / 2.),
            tick: 40,
        }],
        ticks: 100,
        ..Run::default()
    };
    Item::Tick.put(run.data.tail());
    run
}
fn list(runs: impl IntoIterator<Item = Run>) -> Vec<File> {
    runs.into_iter().map(File::memory).collect()
}

#[test]
fn times_are_ranked_apart_for_each_stage_and_kind() {
    let files = list([
        run(3, 20., Kind::Clean),
        run(1, 10.5, Kind::Clean),
        run(2, 10.5, Kind::Clean),
        run(4, 9., Kind::Segmented),
    ]);
    let main = rows(&files, (0, 0), Kind::Clean);
    let order = main.iter().map(|r| (r.file, r.behind)).collect::<Vec<_>>();
    assert_eq!(order, [(1, 0.), (2, 0.), (0, 9.5)], "the older one first");
    assert_eq!(rows(&files, (0, 0), Kind::Segmented)[0].file, 3);
    let stage = rows(&files, (0, 1), Kind::Clean);
    assert_eq!((stage.len(), stage[0].tick), (3, 40));
    assert!(rows(&files, (1, 0), Kind::Clean).is_empty());
    assert!(files.iter().all(|f| f.playable));
    assert_eq!(files[0].find(100, (0, 0)).unwrap().seconds, 20.);
    assert_eq!(files[0].find(40, (0, 1)).unwrap().seconds, 10.);
    assert!(files[0].find(40, (0, 0)).is_none());
}

#[test]
fn a_stage_flown_once_is_listed_once() {
    // Two runs from one save: both files hold the stage before it.
    let first = run(5, 30., Kind::Clean);
    let mut again = run(9, 31., Kind::Segmented);
    again.splits = first.splits.clone();
    let files = list([again, first]);
    assert_eq!(rows(&files, (0, 1), Kind::Clean).len(), 1);
}

#[test]
fn the_best_and_the_newest_stay_and_the_rest_may_go() {
    // The oldest are the fastest; then ever slower ones.
    let files = list((0..150).map(|i| run(i, 50. + i as f64, Kind::Clean)));
    let gone = surplus(&files);
    assert_eq!(gone, (10..150 - NEWEST).collect::<Vec<_>>());
    assert!(surplus(&files[..NEWEST]).is_empty());
    // A slow run with the only time of a bonus is that bonus's best.
    let mut odd = run(20, 999., Kind::Segmented);
    odd.time.as_mut().unwrap().leg = (2, 0);
    let mut files = files;
    files[20] = File::memory(odd);
    assert!(!surplus(&files).contains(&20));
}

#[test]
fn weekly_winners_survive_cleanup_even_outside_the_all_time_top_ten() {
    use super::{BEST, WEEK, surplus_at, week_start};
    let monday = 1_800_230_400; // 18 January 2027, Monday 00:00 UTC
    assert_eq!(week_start(monday), monday);
    assert_eq!(week_start(monday - 1), monday - WEEK);
    assert_eq!(week_start(monday + WEEK - 1), monday);
    assert_eq!(week_start(monday + WEEK), monday + WEEK);
    for track in [0, 2] {
        let finish = |at, seconds| {
            let mut r = run(at, seconds, Kind::Clean);
            r.time.as_mut().unwrap().leg = (track, 0);
            r.splits.clear();
            r
        };
        let mut runs = (1..=BEST as u64)
            .map(|i| finish(monday - i, i as f64))
            .collect::<Vec<_>>();
        let winner = runs.len();
        runs.push(finish(monday, 50.));
        runs.push(finish(monday + 1, 51.));
        // An even faster run exactly at the upper bound belongs to next week.
        let next = runs.len();
        runs.push(finish(monday + WEEK, 40.));
        for i in 1..=NEWEST as u64 {
            runs.push(finish(monday + WEEK + i, 60. + i as f64));
        }
        let files = list(runs);
        assert_eq!(surplus_at(&files, monday + WEEK - 1), [winner + 1, next]);
        assert_eq!(surplus_at(&files, monday + WEEK), [winner, winner + 1]);
    }
}

#[test]
fn only_our_own_whole_files_are_read() {
    for (name, yes) in [
        ("179-main-9.120.run", true),
        ("179-stage3-9.120-segmented-2.run", true),
        ("179-bonus1-9.120.run", true),
        ("179-unfinished.run", true),
        ("main-9.run", false),
        ("179-main-9.120.tmp", false),
        ("best of all.run", false),
    ] {
        assert_eq!(ours(name), yes, "{name}");
    }
    let dir = std::env::temp_dir().join(format!("wosnext-board-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut whole = run(7, 12., Kind::Clean);
    whole.start.carried = Some([0.; 14]);
    whole.write(&dir.join("7-main-12.000.run")).unwrap();
    let bytes = std::fs::read(dir.join("7-main-12.000.run")).unwrap();
    std::fs::write(dir.join("8-main-12.000.run"), &bytes[..bytes.len() - 1]).unwrap();
    std::fs::write(dir.join("9-main-12.000.run"), b"").unwrap();
    std::fs::write(dir.join("mine.run"), &bytes).unwrap();
    let files = read(&dir);
    assert_eq!(files.len(), 1);
    assert_eq!((files[0].head.time, files[0].playable), (whole.time, true));
    assert_eq!(files[0].run().unwrap().items().unwrap(), [Item::Tick]);
    let mut times = Times {
        map: "surf_test".into(),
        ..Times::default()
    };
    files.into_iter().for_each(|f| times.add(f));
    assert_eq!(times.files.len(), 1);
    let mut other = run(1, 1., Kind::Clean);
    other.map = "surf_other".into();
    times.add(File::memory(other));
    assert_eq!(times.files.len(), 1, "a run of the map before");
    // What is taken off the list is named, for the disk thread.
    for i in 0..200 {
        let path = PathBuf::from(format!("{i}"));
        times.add(File::written(
            path,
            run(100 + i, 100. + i as f64, Kind::Clean),
        ));
    }
    let gone = times.drop_surplus();
    assert_eq!(gone.len(), 201 - times.files.len());
    assert!(
        times.files.iter().any(|f| f.head.player == "P7"),
        "the best"
    );
    let left = |p: &PathBuf| {
        let same = |f: &File| matches!(&f.source, Source::Disk(q) if q == p);
        times.files.iter().any(same)
    };
    assert!(!gone.iter().any(left));
    std::fs::remove_dir_all(&dir).unwrap();
}
