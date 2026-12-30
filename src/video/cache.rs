// SPDX-License-Identifier: GPL-2.0-or-later
//! GPU texture residency: an active scene pins its own handles. The cache
//! accounts only the extra references it can retain between scenes.
#[cfg(test)]
mod tests;
use super::Texture;
use std::collections::HashMap;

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
    pub(super) fn get(&mut self, key: &Key) -> Option<T> {
        let (item, _, age) = self.entries.get_mut(key)?;
        self.clock += 1;
        *age = self.clock;
        Some(item.clone())
    }
    pub(super) fn insert(&mut self, key: Key, item: T, bytes: usize) {
        if bytes == 0 || bytes > self.limit {
            return;
        }
        if let Some((_, size, _)) = self.entries.remove(&key) {
            self.used -= size;
        }
        while self.used > self.limit - bytes || self.entries.len() >= 4096 {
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
