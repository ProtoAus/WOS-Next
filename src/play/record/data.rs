// SPDX-License-Identifier: GPL-2.0-or-later
//! The bytes of a recording. A save keeps everything up to its moment; many
//! saves of one run share that beginning instead of copying megabytes.
use std::sync::Arc;

#[derive(Clone, Default, Debug)]
pub struct Data {
    // Whole items only. Always sealed between two of them.
    sealed: Vec<Arc<Vec<u8>>>,
    before: usize,
    tail: Vec<u8>,
}

impl Data {
    pub fn len(&self) -> usize {
        self.before + self.tail.len()
    }
    /// Where the next item goes.
    pub fn tail(&mut self) -> &mut Vec<u8> {
        &mut self.tail
    }
    /// From here on a clone costs next to nothing.
    pub fn seal(&mut self) {
        if !self.tail.is_empty() {
            self.before += self.tail.len();
            self.sealed.push(Arc::new(std::mem::take(&mut self.tail)));
        }
    }
    pub fn chunk(&self, i: usize) -> Option<&[u8]> {
        match self.sealed.get(i) {
            Some(c) => Some(c),
            None => (i == self.sealed.len()).then_some(&self.tail),
        }
    }
    pub fn chunks(&self) -> impl Iterator<Item = &[u8]> {
        self.sealed
            .iter()
            .map(|c| c.as_slice())
            .chain([self.tail.as_slice()])
    }
    /// Back to an earlier length, which was between two items.
    pub fn truncate(&mut self, len: usize) {
        while self.before > len {
            let last = self.sealed.pop().expect("sealed bytes");
            self.before -= last.len();
            self.tail.clear();
            if self.before < len {
                self.tail.extend(&last[..len - self.before]);
            }
        }
        self.tail.truncate(len - self.before);
    }
    /// A copy of everything from one point on.
    #[cfg(test)]
    pub fn since(&self, mut from: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len().saturating_sub(from));
        for c in self.chunks() {
            out.extend(&c[from.min(c.len())..]);
            from = from.saturating_sub(c.len());
        }
        out
    }
}
impl From<Vec<u8>> for Data {
    fn from(tail: Vec<u8>) -> Self {
        Self {
            tail,
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_share_a_beginning_and_can_be_cut_anywhere() {
        let mut d = Data::default();
        let mut plain = vec![];
        for i in 0..100u8 {
            d.tail().extend([i, i]);
            plain.extend([i, i]);
            if i % 7 == 0 {
                d.seal();
                d.seal();
            }
        }
        assert_eq!((d.len(), d.since(0)), (200, plain.clone()));
        for n in (0..=200).step_by(2) {
            let mut cut = d.clone();
            cut.truncate(n);
            assert_eq!((cut.len(), cut.since(0)), (n, plain[..n].to_vec()), "{n}");
            assert_eq!(d.since(n), plain[n..], "{n}");
            cut.tail().push(9);
            assert_eq!(cut.len(), n + 1);
        }
        let Some(first) = d.chunk(0) else { panic!() };
        let copy = d.clone();
        assert!(std::ptr::eq(first, copy.chunk(0).unwrap()), "shared");
    }
}
