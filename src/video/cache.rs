// SPDX-License-Identifier: GPL-2.0-or-later
//! GPU texture residency: an active scene pins its own handles. The cache
//! accounts only the extra references it can retain between scenes.
#[cfg(test)]
mod tests;
use super::Texture;
use std::collections::{HashMap, hash_map::Entry};

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) struct Key {
    descriptor: [u32; 3],
    levels: Vec<(usize, [u8; 32])>,
}
impl Key {
    pub(super) fn of(tex: &Texture) -> Self {
        Self {
            descriptor: [tex.w, tex.h, tex.fmt],
            levels: tex
                .levels
                .iter()
                .map(|m| (m.len(), crate::pack::digest(m)))
                .collect(),
        }
    }
}

// Check before charging the new entry. The caller rejects bytes > limit;
// subtracting first also works when the logical limit is usize::MAX.
fn fits(used: usize, count: usize, bytes: usize, limit: usize) -> bool {
    count < 4096 && used <= limit - bytes
}

pub(super) struct Cache<T> {
    entries: HashMap<Key, (T, usize, u64)>,
    clock: u64,
    pub(super) limit: usize,
    pub(super) used: usize,
}
impl<T: Clone> Cache<T> {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            clock: 0,
            limit,
            used: 0,
        }
    }
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
    fn get(&mut self, key: &Key) -> Option<&T> {
        let (item, _, age) = self.entries.get_mut(key)?;
        self.clock += 1;
        *age = self.clock;
        Some(item)
    }
    fn insert(&mut self, key: Key, item: T, bytes: usize) {
        if bytes == 0 || bytes > self.limit {
            return;
        }
        if let Some((_, size, _)) = self.entries.remove(&key) {
            self.used -= size;
        }
        while !fits(self.used, self.entries.len(), bytes, self.limit) {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, (_, _, age))| age)
                .unwrap()
                .0
                .clone();
            self.used -= self.entries.remove(&oldest).unwrap().1;
        }
        self.clock += 1;
        self.used += bytes;
        self.entries.insert(key, (item, bytes, self.clock));
    }
}

/// A single GPU submission. Track binding indices, never additional image
/// owners: the renderer must abort pending commands before releasing images.
/// Dropping this batch also discards hits so a failed load cannot age the LRU.
#[derive(Default)]
pub(super) struct Batch {
    hits: Vec<Key>,
    staged: HashMap<Key, (usize, usize)>, // last binding, payload bytes
    saved: usize,
    shared: usize,
    shared_bytes: usize,
}
impl Batch {
    pub(super) fn bind<T: Clone, E>(
        &mut self,
        cache: &Cache<T>,
        images: &mut Vec<T>,
        key: Option<Key>,
        bytes: usize,
        upload: impl FnOnce() -> Result<T, E>,
    ) -> Result<(), E> {
        let Some(key) = key else {
            images.push(upload()?);
            return Ok(());
        };
        if let Some((image, _, _)) = cache.entries.get(&key) {
            images.push(image.clone());
            self.hits.push(key);
            self.saved += bytes;
            return Ok(());
        }
        match self.staged.entry(key) {
            Entry::Vacant(slot) => {
                let image = upload()?;
                slot.insert((images.len(), bytes));
                images.push(image);
            }
            Entry::Occupied(mut slot) => {
                let (last, _) = slot.get_mut();
                let image = images[*last].clone();
                *last = images.len();
                self.shared += 1;
                self.shared_bytes += bytes;
                images.push(image);
            }
        }
        Ok(())
    }

    pub(super) fn stats(&self) -> (usize, usize, usize, usize) {
        (self.hits.len(), self.saved, self.shared, self.shared_bytes)
    }

    pub(super) fn publish<T: Clone>(self, cache: &mut Cache<T>, images: &[T]) {
        for key in self.hits {
            cache.get(&key);
        }
        // Reproduce the original last-use order regardless of hash seed or
        // worker scheduling. No duplicate admissions or repeated charges.
        let mut staged: Vec<_> = self.staged.into_iter().collect();
        staged.sort_unstable_by_key(|(_, (last, _))| *last);
        for (key, (last, bytes)) in staged {
            cache.insert(key, images[last].clone(), bytes);
        }
    }
}
