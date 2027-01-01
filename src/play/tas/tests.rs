// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use std::fs;
use wosnext::{labfeed::Dot, simulation::Player};

fn garden() -> &'static Map {
    Map::named("surf_garden").unwrap()
}
fn finish(ticks: usize) -> Batch {
    let sample = Dot::sample(&Player::default(), false, false);
    Batch {
        phase: Phase::Verified,
        width: 24,
        round: 2,
        steps: 88,
        kept: 1,
        zero: 2,
        lead: vec![sample; ticks + 3],
        paths: vec![],
        pruned: vec![],
    }
}
fn entry(stage: usize, ticks: usize) -> Entry {
    Entry::new(garden(), (0, stage), 12345, finish(ticks)).unwrap()
}

#[test]
fn rejects_invalid_legs_searches_and_partial_or_empty_lines() {
    for leg in [(1, 0), (0, 11), (1, 1)] {
        assert!(Entry::new(garden(), leg, 1, finish(100)).is_err());
    }
    for phase in [Phase::Launch, Phase::Search, Phase::Partial] {
        assert!(
            Entry::new(
                garden(),
                (0, 1),
                1,
                Batch {
                    phase,
                    ..finish(100)
                }
            )
            .is_err()
        );
    }
    assert!(Entry::new(garden(), (0, 0), 1, finish(0)).is_err());
    assert!(Entry::new(Map::named("surf_boreas").unwrap(), (0, 1), 1, finish(1)).is_err());
}
#[test]
fn ranks_each_leg_without_the_runup_and_retains_ten_distinct_lines() {
    let mut list = List::default();
    for n in (1..=12).rev() {
        assert_eq!(list.insert(entry(2, n)).unwrap(), 1);
    }
    assert!(list.insert(entry(2, 7)).is_err());
    assert!(list.insert(entry(2, 20)).is_err());
    assert_eq!(list.insert(entry(0, 18)).unwrap(), 1);
    assert_eq!(list.insert(entry(1, 11)).unwrap(), 1);
    assert_eq!(list.0.len(), LIMIT + 2);
    assert_eq!(list.0[2].ticks(), 1);
    assert_eq!(list.0.last().unwrap().ticks(), 10);
}
#[test]
fn merges_other_writers_and_preserves_a_damaged_or_incompatible_file() {
    let dir = std::env::temp_dir().join(format!(
        "wos-tas-{}-{}",
        std::process::id(),
        super::super::record::now()
    ));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("board.tas");
    store::publish(garden(), &file, entry(1, 45)).unwrap();
    store::publish(garden(), &file, entry(1, 40)).unwrap();
    let lines = store::load(garden(), &file).unwrap().0;
    assert_eq!(lines.len(), 2);
    assert_eq!(*lines[0].frame, finish(40));
    assert!(store::load(Map::named("surf_anubis").unwrap(), &file).is_err());
    let mut data = fs::read(&file).unwrap();
    data[12] ^= 1;
    fs::write(&file, &data).unwrap();
    assert!(store::publish(garden(), &file, entry(1, 37)).is_err());
    assert_eq!(fs::read(&file).unwrap(), data);
    fs::remove_dir_all(dir).unwrap();
}
