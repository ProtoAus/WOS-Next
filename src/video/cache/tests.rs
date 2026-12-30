// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

fn texture(mark: u8) -> Texture {
    Texture {
        w: 4,
        h: 4,
        fmt: 0,
        levels: vec![vec![mark; 64], vec![mark; 16], vec![mark; 4]],
    }
}
fn key(mark: u8) -> Key {
    Key::of(&texture(mark))
}

#[test]
fn identity_includes_layout_mip_boundaries_and_every_byte() {
    let base = key(37);
    assert_eq!(base, key(37));
    for level in 0..3 {
        for i in 0..texture(37).levels[level].len() {
            let mut tex = texture(37);
            tex.levels[level][i] ^= 1;
            assert_ne!(base, Key::of(&tex));
        }
    }
    for mode in 0..6 {
        let mut tex = texture(37);
        match mode {
            0 => tex.w += 1,
            1 => tex.h += 1,
            2 => tex.fmt = 13,
            3 => tex.fmt |= 1 << 31,
            4 => tex.levels.push(vec![]),
            _ => {
                // identical flattened bytes and count, different per-level lengths
                let byte = tex.levels[0].pop().unwrap();
                tex.levels[1].push(byte);
            }
        }
        assert_ne!(base, Key::of(&tex));
    }
    let mut tex = texture(37);
    tex.levels[1].fill(119);
    let before = Key::of(&tex);
    tex.levels.swap(1, 2);
    assert_ne!(before, Key::of(&tex));
}
#[test]
fn recency_is_not_insertion_order_and_multi_eviction_restores_budget() {
    let mut c = Cache::<u32>::new(100);
    for id in 1..=3 {
        c.insert(key(id), id as u32, 30);
    }
    assert_eq!((c.len(), c.used), (3, 90));
    assert_eq!(c.get(&key(1)), Some(1));
    assert_eq!(c.get(&key(88)), None);
    c.insert(key(4), 4, 40);
    assert_eq!(c.get(&key(2)), None);
    assert_eq!((c.len(), c.used), (3, 100));
    c.insert(key(5), 5, 59);
    assert_eq!((c.len(), c.used), (2, 99));
    assert_eq!(c.get(&key(1)), None);
    assert_eq!(c.get(&key(3)), None);
    assert_eq!(c.get(&key(4)), Some(4));
    assert_eq!(c.get(&key(5)), Some(5));
    c.insert(key(6), 6, 100);
    assert_eq!((c.len(), c.used), (1, 100));
    assert_eq!(c.get(&key(6)), Some(6));
}
#[test]
fn replacement_refreshes_age_and_charges_only_the_new_size() {
    let mut c = Cache::<u32>::new(64);
    c.insert(key(1), 1, 40);
    c.insert(key(2), 2, 24);
    c.insert(key(1), 101, 16);
    assert_eq!((c.len(), c.used), (2, 40));
    c.insert(key(3), 3, 32);
    assert_eq!(c.get(&key(2)), None);
    assert_eq!(c.get(&key(1)), Some(101));
    assert_eq!((c.len(), c.used), (2, 48));
    c.insert(key(1), 102, 48);
    assert_eq!((c.len(), c.used), (1, 48));
    assert_eq!(c.get(&key(1)), Some(102));
}
#[test]
fn oversized_and_disabled_never_admit_or_evict() {
    let mut c = Cache::<u32>::new(16);
    c.insert(key(1), 1, 16);
    c.insert(key(2), 2, usize::MAX);
    assert_eq!(c.get(&key(2)), None);
    assert_eq!(c.get(&key(1)), Some(1));
    assert_eq!((c.len(), c.used), (1, 16));
    let mut disabled = Cache::<u32>::new(0);
    for n in [1, 0, usize::MAX] {
        disabled.insert(key(3), 3, n);
    }
    assert_eq!(disabled.get(&key(3)), None);
    assert_eq!((disabled.len(), disabled.used), (0, 0));
}
#[test]
fn accounting_never_wraps_for_large_logical_sizes() {
    let mut c = Cache::<u32>::new(usize::MAX);
    c.insert(key(1), 1, usize::MAX - 1);
    c.insert(key(2), 2, 2);
    assert_eq!((c.len(), c.used), (1, 2));
    assert_eq!(c.get(&key(1)), None);
    assert_eq!(c.get(&key(2)), Some(2));
}
