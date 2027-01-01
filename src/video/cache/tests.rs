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
    assert_eq!(c.get(&key(1)), Some(&1));
    assert_eq!(c.get(&key(88)), None);
    c.insert(key(4), 4, 40);
    assert_eq!(c.get(&key(2)), None);
    assert_eq!((c.len(), c.used), (3, 100));
    c.insert(key(5), 5, 59);
    assert_eq!((c.len(), c.used), (2, 99));
    assert_eq!(c.get(&key(1)), None);
    assert_eq!(c.get(&key(3)), None);
    assert_eq!(c.get(&key(4)), Some(&4));
    assert_eq!(c.get(&key(5)), Some(&5));
    c.insert(key(6), 6, 100);
    assert_eq!((c.len(), c.used), (1, 100));
    assert_eq!(c.get(&key(6)), Some(&6));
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
    assert_eq!(c.get(&key(1)), Some(&101));
    assert_eq!((c.len(), c.used), (2, 48));
    c.insert(key(1), 102, 48);
    assert_eq!((c.len(), c.used), (1, 48));
    assert_eq!(c.get(&key(1)), Some(&102));
}
#[test]
fn oversized_and_disabled_never_admit_or_evict() {
    let mut c = Cache::<u32>::new(16);
    c.insert(key(1), 1, 16);
    c.insert(key(2), 2, usize::MAX);
    assert_eq!(c.get(&key(2)), None);
    assert_eq!(c.get(&key(1)), Some(&1));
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
    assert_eq!(c.get(&key(2)), Some(&2));
}

#[test]
fn bind_once_keep_slots_and_release_only_after_the_last_owner() {
    use std::rc::Rc;
    let mut cache = Cache::new(84);
    let mut batch = Batch::default();
    let mut images = vec![];
    let mut uploads = 0;
    for mark in [Some(1), None, Some(2), Some(1), None, Some(1)] {
        batch
            .bind(&cache, &mut images, mark.map(key), 84, || {
                uploads += 1;
                Ok::<_, ()>(Rc::new(uploads))
            })
            .unwrap();
    }
    assert_eq!(uploads, 4);
    assert_eq!(
        images.iter().map(|image| **image).collect::<Vec<_>>(),
        [1, 2, 3, 1, 4, 1]
    );
    assert!(Rc::ptr_eq(&images[0], &images[5]));
    assert_eq!(batch.stats(), (0, 0, 2, 168));
    assert_eq!((cache.len(), cache.used), (0, 0));
    let shared = Rc::downgrade(&images[0]);
    batch.publish(&mut cache, &images);
    assert_eq!((cache.len(), cache.used), (1, 84));
    let mut warm = Batch::default();
    let mut next = Vec::new();
    for _ in 0..2 {
        warm.bind(&cache, &mut next, Some(key(1)), 84, || {
            Err("should be resident")
        })
        .unwrap();
    }
    assert_eq!(warm.stats(), (2, 168, 0, 0));
    warm.publish(&mut cache, &next);
    drop(cache);
    drop(images);
    assert_eq!(shared.strong_count(), 2);
    drop(next);
    assert!(shared.upgrade().is_none());
}

#[test]
fn failed_upload_or_submission_does_not_publish_or_touch_recency() {
    let mut cache = Cache::new(168);
    cache.insert(key(1), 1, 84);
    cache.insert(key(2), 2, 84);
    for fail_upload in [true, false] {
        let mut batch = Batch::default();
        let mut images = Vec::new();
        batch
            .bind(&cache, &mut images, Some(key(1)), 84, || Err("warm"))
            .unwrap();
        let new = batch.bind(&cache, &mut images, Some(key(3)), 84, || {
            if fail_upload { Err("upload") } else { Ok(3) }
        });
        assert_eq!(new.is_err(), fail_upload);
        // No publish: either the upload failed or the submit did.
        drop(batch);
        assert_eq!((cache.len(), cache.used, cache.clock), (2, 168, 2));
        assert!(cache.get(&key(3)).is_none());
    }
    cache.insert(key(4), 4, 84);
    assert!(cache.get(&key(1)).is_none());
    assert_eq!(cache.get(&key(2)), Some(&2));
}

#[test]
fn check_both_caps_including_exact_fit_and_the_4097th_key() {
    for count in [0, 4095, 4096] {
        for limit in [1, 84, usize::MAX] {
            for bytes in [1, limit] {
                for used in [0, limit - bytes, limit] {
                    assert_eq!(
                        fits(used, count, bytes, limit),
                        count != 4096 && used.checked_add(bytes).is_some_and(|v| v <= limit)
                    );
                }
            }
        }
    }
    let distinct = |id| Key {
        descriptor: [id, 1, 0],
        levels: vec![],
    };
    let mut cache = Cache::new(8192);
    for i in 1..=4096 {
        cache.insert(distinct(i), i, 1);
    }
    assert_eq!(cache.get(&distinct(1)), Some(&1));
    cache.insert(distinct(4097), 4097, 1);
    assert_eq!((cache.len(), cache.used), (4096, 4096));
    assert!(cache.get(&distinct(2)).is_none());
    assert_eq!(cache.get(&distinct(4097)), Some(&4097));
}

#[test]
fn compare_with_sequential_admission_including_repeated_evictions() {
    // Replay the old per-binding policy (hits first, then every miss). Compare
    // surviving keys and full LRU order, not absolute clock ticks or handles.
    let mut seed = 17u32;
    let mut cache = Cache::new(19);
    let mut reference = Cache::new(19);
    let keys: Vec<_> = (0..11).map(key).collect();
    for _ in 0..256 {
        let mut batch = Batch::default();
        let mut images = vec![];
        let mut missed = Vec::new();
        let mut uploaded = std::collections::HashSet::new();
        for _ in 0..19 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let i = seed as usize % keys.len();
            let k = &keys[i];
            let size = 1 + i % 6;
            if reference.get(k).is_none() {
                missed.push((k.clone(), i, size));
            }
            batch
                .bind(&cache, &mut images, Some(k.clone()), size, || {
                    assert!(uploaded.insert(i));
                    Ok::<_, ()>(i)
                })
                .unwrap();
            assert_eq!(images.last(), Some(&i));
        }
        for (k, i, size) in missed {
            reference.insert(k, i, size);
        }
        batch.publish(&mut cache, &images);
        let order = |c: &Cache<usize>| {
            let mut entries: Vec<_> = c.entries.values().collect();
            entries.sort_unstable_by_key(|(_, _, age)| *age);
            entries
                .into_iter()
                .map(|(id, _, _)| *id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (cache.used, order(&cache)),
            (reference.used, order(&reference))
        );
    }
}
