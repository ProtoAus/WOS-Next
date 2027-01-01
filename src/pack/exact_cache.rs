// SPDX-License-Identifier: GPL-2.0-or-later
//! Process-local memoization for one deterministic decoder per cache. Only the
//! exact decoder input and requested output length may influence its result.
use std::sync::{Arc, Mutex};

// Bound metadata and the number of full comparisons even for tiny inputs.
const SLOTS: usize = 8;

pub(crate) struct ExactCache<const N: usize = SLOTS> {
    budget: usize,
    state: Mutex<State>,
}

struct State {
    // Reused entries first, then first encounters. MRU first in each group.
    slots: Vec<Slot>,
    generation: usize,
    filling: bool,
    paused: bool,
    hits: usize,
    decoded_bytes_saved: usize,
}

struct Slot {
    reused: bool,
    entry: Arc<Entry>,
}

struct Entry {
    key_len: usize,
    bytes: Vec<u8>, // source followed by decoded bytes
}

impl<const N: usize> ExactCache<N> {
    /// Byte budget covers key + payload buffers, including pinned readers and
    /// an in-progress fill. Small slot/Arc metadata and caller buffers are extra.
    pub(crate) const fn new(budget: usize) -> Self {
        assert!(N > 0);
        Self {
            budget,
            state: Mutex::new(State {
                slots: Vec::new(),
                generation: 0,
                filling: false,
                paused: false,
                hits: 0,
                decoded_bytes_saved: 0,
            }),
        }
    }

    // Do not reclaim a pinned reader's budget. Retry it on the next pressure
    // sample. An in-flight fill keeps its reservation but cannot publish while
    // paused; normal decoding and the caller's own buffers are unaffected.
    pub(super) fn set_paused(&self, paused: bool) {
        if let Ok(mut state) = self.state.lock() {
            if paused || state.paused {
                state.slots.retain(|s| Arc::strong_count(&s.entry) > 1);
            }
            state.paused = paused;
        }
    }

    pub(crate) fn totals(&self) -> Option<(usize, usize, usize)> {
        let state = self.state.lock().ok()?;
        let retained = state.slots.iter().map(|s| s.entry.bytes.capacity()).sum();
        Some((state.hits, state.decoded_bytes_saved, retained))
    }

    /// Call only after the ordinary header, range, budget and allocation checks.
    /// On a miss, `decode` must fill all of `out` on success. Errors pass through
    /// unchanged; the caller always owns its output and can mutate it freely.
    pub(crate) fn decode_into<E>(
        &self,
        source: &[u8],
        out: &mut [u8],
        decode: impl FnOnce(&mut [u8]) -> Result<(), E>,
    ) -> Result<(), E> {
        let Some(cost) = source.len().checked_add(out.len()) else {
            return decode(out);
        };
        if cost > self.budget || out.is_empty() {
            return decode(out);
        }
        let Some((generation, candidates)) = self.candidates(source.len(), cost) else {
            return decode(out);
        };
        // Never compare or copy large buffers under the metadata lock.
        for entry in candidates.into_iter().flatten() {
            let (key, payload) = entry.bytes.split_at(entry.key_len);
            if key == source {
                out.copy_from_slice(payload);
                self.promote(&entry);
                return Ok(());
            }
        }
        decode(out)?;
        self.remember(generation, source, out, cost);
        Ok(())
    }

    fn candidates(&self, key_len: usize, cost: usize) -> Option<(usize, [Option<Arc<Entry>>; N])> {
        let state = self.state.lock().ok()?;
        if state.paused {
            return None;
        }
        let entries = std::array::from_fn(|i| {
            let entry = &state.slots.get(i)?.entry;
            (entry.key_len == key_len && entry.bytes.len() == cost).then(|| Arc::clone(entry))
        });
        Some((state.generation, entries))
    }

    fn promote(&self, entry: &Arc<Entry>) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if let Some(i) = state
            .slots
            .iter()
            .position(|s| Arc::ptr_eq(&s.entry, entry))
        {
            state.slots[..=i].rotate_right(1);
            state.slots[0].reused = true;
            state.hits = state.hits.saturating_add(1);
            state.decoded_bytes_saved = state
                .decoded_bytes_saved
                .saturating_add(entry.bytes.len() - entry.key_len);
        }
    }

    fn remember(&self, generation: usize, source: &[u8], out: &[u8], cost: usize) {
        let retired = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            // Only one fill at a time. Parallel texture jobs usually have
            // different sizes: another publication can only duplicate this
            // miss if both the source and decoded lengths match.
            if state.paused
                || state.filling
                || (generation != state.generation
                    && state
                        .slots
                        .iter()
                        .any(|s| s.entry.key_len == source.len() && s.entry.bytes.len() == cost))
            {
                return;
            }
            let mut keep = state.slots.len();
            let mut used: usize = state.slots.iter().map(|s| s.entry.bytes.capacity()).sum();
            while keep == N || used > self.budget - cost {
                let victim = &state.slots[keep - 1].entry;
                // A snapshot holds a strong reference until comparison/copy ends.
                // Don't spend its space twice, or wait on a reader.
                if Arc::strong_count(victim) != 1 {
                    return;
                }
                used -= victim.bytes.capacity();
                keep -= 1;
            }
            state.filling = true;
            state.slots.split_off(keep)
        };
        drop(retired);
        let mut bytes = Vec::new();
        let entry = if bytes.try_reserve_exact(cost).is_ok() && bytes.capacity() == cost {
            bytes.extend_from_slice(source);
            bytes.extend_from_slice(out);
            Some(Arc::new(Entry {
                key_len: source.len(),
                bytes,
            }))
        } else {
            drop(bytes);
            None
        };
        self.finish_fill(entry);
    }

    fn finish_fill(&self, entry: Option<Arc<Entry>>) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.paused {
            // Free the unpublished copy before another fill can spend its budget.
            drop(entry);
        } else if let Some(entry) = entry {
            let i = state.slots.partition_point(|s| s.reused);
            state.slots.insert(
                i,
                Slot {
                    reused: false,
                    entry,
                },
            );
            state.generation = state.generation.wrapping_add(1);
        }
        state.filling = false;
    }
}

#[cfg(test)]
#[path = "exact_cache_tests.rs"]
mod tests;
