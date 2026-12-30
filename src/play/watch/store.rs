// SPDX-License-Identifier: GPL-2.0-or-later
//! A list that only grows and is hardly ever read: an hour of a watched run is
//! 240,000 states of the player. All but its end is packed; what is looked at
//! stays unpacked for a while.
use crate::zstd;

/// How many are packed together; the same number at least stays open.
pub struct Store<T, const N: usize> {
    packed: Vec<(T, zstd::Block)>,
    open: Vec<T>,
    // Two, as neighbours are read together. The older one goes.
    near: [(usize, Vec<T>); 2],
}

impl<T: Copy, const N: usize> Default for Store<T, N> {
    fn default() -> Self {
        Self {
            packed: vec![],
            open: vec![],
            near: [(usize::MAX, vec![]), (usize::MAX, vec![])],
        }
    }
}

impl<T: Copy, const N: usize> Store<T, N> {
    pub fn len(&self) -> usize {
        self.packed.len() * N + self.open.len()
    }
    pub fn push(&mut self, value: T) {
        if self.open.len() == N * 2 {
            self.pack();
        }
        self.open.push(value);
    }
    fn pack(&mut self) {
        let block = zstd::pack_values(&self.open[..N]);
        self.packed.push((self.open[0], block));
        self.open.drain(..N);
    }
    /// Little or nothing more will come.
    pub fn close(&mut self) {
        while self.open.len() > N {
            self.pack();
        }
        self.open.shrink_to_fit();
    }
    pub fn last(&self) -> Option<&T> {
        self.open.last()
    }
    /// The open end can be changed: at least the last value.
    pub fn end(&mut self) -> &mut Vec<T> {
        &mut self.open
    }

    fn block(&mut self, i: usize) -> &[T] {
        if self.near[0].0 != i {
            self.near.swap(0, 1);
        }
        if self.near[0].0 != i {
            // SAFETY: push made it from values of this type.
            self.near[0] = (i, unsafe { zstd::unpack_values(&self.packed[i].1) });
        }
        &self.near[0].1
    }
    pub fn get(&mut self, i: usize) -> Option<T> {
        match i.checked_sub(self.packed.len() * N) {
            Some(i) => self.open.get(i).copied(),
            None => Some(self.block(i / N)[i % N]),
        }
    }
    /// How many at the beginning are so, where all after them are not.
    pub fn partition_point(&mut self, so: impl Fn(&T) -> bool) -> usize {
        let n = self.packed.len();
        if n == 0 || self.open.first().is_some_and(&so) {
            return n * N + self.open.partition_point(so);
        }
        match self.packed.partition_point(|(first, _)| so(first)) {
            0 => 0,
            b => (b - 1) * N + self.block(b - 1).partition_point(so),
        }
    }

    /// Bytes in memory, about.
    #[cfg(test)]
    pub fn size(&self) -> usize {
        let packed = self.packed.iter().map(|(_, b)| b.size() + size_of::<T>());
        packed.sum::<usize>() + (self.open.len() + 2 * N) * size_of::<T>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_back_what_it_was_given() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        struct Mixed(u8, Option<f64>, Option<bool>, [f32; 3]);
        let value = |i: usize| {
            let x = i as f32 * 0.37;
            let half = i.is_multiple_of(3).then_some(i as f64 / 3.);
            Mixed(i as u8, half, Some(i & 1 == 0), [x, -x, x * x])
        };
        let mut s = Store::<Mixed, 64>::default();
        assert_eq!(
            (s.len(), s.get(0), s.partition_point(|_| true)),
            (0, None, 0)
        );
        for i in 0..1000 {
            s.push(value(i));
            assert_eq!(s.last(), Some(&value(i)));
        }
        assert!(s.packed.len() >= 13 && s.open.len() >= 64);
        for i in (0..1000).rev().chain([5, 700, 6, 701, 999, 0]) {
            assert_eq!(s.get(i), Some(value(i)));
        }
        assert_eq!(s.get(1000), None);
        for n in 0..=1000 {
            let below = |v: &Mixed| v.3[0] < n as f32 * 0.37;
            assert_eq!(s.partition_point(below), n);
        }
        // The end can be taken back.
        s.end().pop();
        assert_eq!((s.len(), s.last()), (999, Some(&value(998))));
    }
}
