// SPDX-License-Identifier: GPL-2.0-or-later
use super::SLOTS;
use std::{sync::Barrier, thread};
type ExactCache = super::ExactCache;

fn request(cache: &ExactCache, source: &[u8], n: usize) -> bool {
    let mut called = false;
    let mut out = vec![0; n];
    cache
        .decode_into(source, &mut out, |out| {
            assert!(cache.state.try_lock().is_ok());
            called = true;
            out.fill(source[0]);
            Ok::<_, ()>(())
        })
        .unwrap();
    assert_eq!(out, vec![source[0]; n]);
    let state = cache.state.lock().unwrap();
    assert!(state.slots.len() <= SLOTS);
    assert!(
        state
            .slots
            .iter()
            .map(|s| s.entry.bytes.capacity())
            .sum::<usize>()
            <= cache.budget
    );
    !called
}

#[test]
fn full_source_and_decoded_length_required_even_with_same_total_cost() {
    let cache = ExactCache::new(256);
    let mut src = [3; 32];
    assert!(!request(&cache, &src, 8));
    src[17] = 4;
    assert!(!request(&cache, &src, 8));
    assert!(!request(&cache, &src[..31], 9));
    assert!(!request(&cache, &src, 9));
    assert!(request(&cache, &src, 8));
    src[17] = 3;
    assert!(request(&cache, &src, 8));
}

#[test]
fn errors_are_not_cached_and_output_is_not_shared() {
    let cache = ExactCache::new(32);
    let mut out = [0; 4];
    for error in ["first", "second"] {
        assert_eq!(
            cache.decode_into(b"x", &mut out, |out| {
                out[0] = 1;
                Err(error)
            }),
            Err(error)
        );
        assert_eq!(out[0], 1);
    }
    cache
        .decode_into(b"x", &mut out, |out| {
            out.copy_from_slice(b"good");
            Ok::<_, ()>(())
        })
        .unwrap();
    for _ in 0..2 {
        out.fill(0);
        cache
            .decode_into(b"x", &mut out, |_| Err("unexpected miss"))
            .unwrap();
        assert_eq!(&out, b"good");
    }
}

#[test]
fn exact_budget_aba_oversize_bypass_and_multiple_evictions() {
    let cache = ExactCache::new(12);
    assert!(!request(&cache, b"aa", 4));
    assert!(!request(&cache, b"bb", 4));
    assert!(request(&cache, b"aa", 4));
    for _ in 0..2 {
        assert!(!request(&cache, b"oversized", 4));
    }
    assert!(request(&cache, b"bb", 4));
    assert!(!request(&cache, b"c", 11));
    assert!(request(&cache, b"c", 11));
    assert_eq!(cache.state.lock().unwrap().slots.len(), 1);
    assert!(!request(&ExactCache::new(0), b"a", 1));
}

#[test]
fn a_scan_of_cold_entries_does_not_displace_a_reused_entry() {
    let cache = ExactCache::new(1024);
    assert!(!request(&cache, &[0], 8));
    assert!(request(&cache, &[0], 8));
    for n in 1..=32 {
        assert!(!request(&cache, &[n], 8));
    }
    assert!(request(&cache, &[0], 8));
    assert!(request(&cache, &[32], 8));
    assert!(!request(&cache, &[1], 8));
}

#[test]
fn pinned_snapshot_blocks_reuse_of_its_budget_not_decoding() {
    let cache = ExactCache::new(5);
    assert!(!request(&cache, b"a", 4));
    let snapshot = cache.candidates(1, 5).unwrap();
    assert!(!request(&cache, b"b", 4));
    assert!(request(&cache, b"a", 4));
    drop(snapshot);
    assert!(!request(&cache, b"b", 4));
    assert!(request(&cache, b"b", 4));
}

#[test]
fn racing_misses_publish_once_without_serializing_decoders() {
    let cache = ExactCache::new(64);
    let barrier = Barrier::new(2);
    thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                let mut out = [0; 8];
                cache
                    .decode_into(b"a", &mut out, |out| {
                        barrier.wait();
                        out.fill(b'a');
                        Ok::<_, ()>(())
                    })
                    .unwrap();
                assert_eq!(&out, b"aaaaaaaa");
            });
        }
    });
    assert_eq!(cache.state.lock().unwrap().slots.len(), 1);
    assert!(request(&cache, b"a", 8));
}

#[test]
fn unrelated_publication_during_decode_does_not_lose_the_fill() {
    let cache = ExactCache::new(32);
    cache
        .decode_into(b"aa", &mut [0; 8], |out| {
            assert!(!request(&cache, b"b", 8));
            out.fill(b'a');
            Ok::<_, ()>(())
        })
        .unwrap();
    assert!(request(&cache, b"aa", 8));
    assert!(request(&cache, b"b", 8));
    assert_eq!(cache.totals(), Some((2, 16, 19)));
}

#[test]
fn pressure_releases_unpinned_bytes_and_blocks_hits_and_new_fills() {
    let cache = ExactCache::new(11);
    assert!(!request(&cache, b"a", 4));
    assert!(!request(&cache, b"bb", 4));
    assert!(request(&cache, b"a", 4));
    let pinned = cache.candidates(1, 5).unwrap();
    cache.set_paused(true);
    assert_eq!(cache.totals(), Some((1, 4, 5)));
    assert!(!request(&cache, b"a", 4));
    assert!(!request(&cache, b"bb", 4));
    drop(pinned);
    cache.set_paused(true);
    assert_eq!(cache.totals(), Some((1, 4, 0)));
    cache.set_paused(false);
    assert!(!request(&cache, b"a", 4));
    assert!(request(&cache, b"a", 4));
}

#[test]
fn pressure_during_decode_keeps_output_but_not_the_cache_copy() {
    let cache = ExactCache::new(16);
    let mut out = [0; 8];
    cache
        .decode_into(b"x", &mut out, |buf| {
            cache.set_paused(true);
            buf.fill(7);
            Ok::<_, ()>(())
        })
        .unwrap();
    assert_eq!(out, [7; 8]);
    assert_eq!(cache.totals(), Some((0, 0, 0)));
    cache.set_paused(false);
    assert!(!request(&cache, b"x", 8));
}

#[test]
fn paused_publication_discards_the_completed_copy_and_releases_its_reservation() {
    let cache = ExactCache::new(5);
    cache.state.lock().unwrap().filling = true;
    cache.set_paused(true);
    let entry = super::Arc::new(super::Entry {
        key_len: 1,
        bytes: vec![1; 5],
    });
    let weak = super::Arc::downgrade(&entry);
    cache.finish_fill(Some(entry));
    assert!(weak.upgrade().is_none());
    assert_eq!(cache.totals(), Some((0, 0, 0)));
    cache.set_paused(false);
    assert!(!request(&cache, b"x", 4));
    assert!(request(&cache, b"x", 4));
}

#[test]
fn poison_bypasses_even_a_previous_hit() {
    let cache = ExactCache::new(16);
    assert!(!request(&cache, b"a", 4));
    assert!(
        std::panic::catch_unwind(|| {
            let _guard = cache.state.lock().unwrap();
            panic!("synthetic poison");
        })
        .is_err()
    );
    assert_eq!(
        cache.decode_into(b"a", &mut [0; 4], |_| Err("original error")),
        Err("original error")
    );
}
