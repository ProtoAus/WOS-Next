// SPDX-License-Identifier: GPL-2.0-or-later
//! The path of the feet, one point every second tick. Only a picture: no
//! timing, loading or checking ever reads it.
use crate::scene::{V, add, dot, scale};

/// 12 minutes of constant motion. A longer line loses its oldest quarter.
pub const POINTS: usize = 24_000;
// Drawn segments: how far they may leave the path, and how many points one
// may replace.
const LOOSE: f32 = 0.75;
const JOIN: usize = 16;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Line {
    pub points: Vec<V>,
    /// Points not joined to the one before them: the far side of a teleport.
    pub breaks: Vec<u32>,
    pub ticks: u32,
}

fn sub(a: V, b: V) -> V {
    add(a, scale(b, -1.))
}

impl Line {
    pub fn clear(&mut self) {
        self.points.clear();
        self.breaks.clear();
        self.ticks = 0;
    }

    /// Once per flown tick. `jumped`: a teleport, so no segment to this point.
    pub fn fly(&mut self, pos: V, jumped: bool) {
        self.ticks = self.ticks.saturating_add(1);
        if jumped {
            self.breaks.push(self.points.len() as u32);
            self.points.push(pos);
        } else if self.ticks & 1 == 0 || self.points.is_empty() {
            self.reach(pos);
        }
        if self.points.len() > POINTS {
            let n = POINTS / 4;
            self.points.drain(..n);
            self.breaks.retain_mut(|b| {
                let keep = *b as usize > n;
                *b = b.saturating_sub(n as u32);
                keep
            });
        }
    }

    /// Take back the last ticks: cut at the point nearest to where they began.
    pub fn rewind(&mut self, pos: V, ticks: u32) {
        let from = self.points.len().saturating_sub(ticks as usize / 2 + 3);
        let near = |p: &V| dot(sub(*p, pos), sub(*p, pos));
        if let Some(i) = (from..self.points.len())
            .min_by(|&a, &b| near(&self.points[a]).total_cmp(&near(&self.points[b])))
        {
            self.points.truncate(i + 1);
        }
        let n = self.points.len() as u32;
        self.breaks.retain(|&b| b < n);
        self.ticks = self.ticks.saturating_sub(ticks);
        self.reach(pos);
    }

    /// End exactly here. Standing still adds nothing.
    pub fn reach(&mut self, pos: V) {
        let near = self.points.last().is_some_and(|&last| {
            let d = sub(pos, last);
            dot(d, d) < 1.
        });
        if !near {
            self.points.push(pos);
        }
    }

    /// The part from one point on, for the last try after a load.
    pub fn since(&self, first: usize, ticks: u32) -> Self {
        let first = first.min(self.points.len());
        Self {
            points: self.points[first..].to_vec(),
            breaks: self
                .breaks
                .iter()
                .filter_map(|&b| (b as usize).checked_sub(first))
                .filter(|&b| b > 0)
                .map(|b| b as u32)
                .collect(),
            ticks: self.ticks.saturating_sub(ticks),
        }
    }

    /// Segments to draw: a straight stretch needs one, not dozens.
    pub fn segments(&self) -> Vec<[V; 2]> {
        let mut out = vec![];
        let mut breaks = self.breaks.iter().map(|&b| b as usize).peekable();
        let p = &self.points;
        let mut a = 0;
        while a + 1 < p.len() {
            while breaks.next_if(|&b| b <= a).is_some() {}
            let stop = breaks.peek().map_or(p.len(), |&b| b.min(p.len()));
            if a + 1 >= stop {
                a = stop;
                continue;
            }
            let mut b = a + 1;
            while b + 1 < stop && b - a < JOIN && straight(&p[a..=b + 1]) {
                b += 1;
            }
            out.push([p[a], p[b]]);
            a = b;
        }
        out
    }
}

fn straight(p: &[V]) -> bool {
    let [a, .., b] = p else { return true };
    let along = sub(*b, *a);
    let len2 = dot(along, along).max(1e-6);
    p.iter().all(|&q| {
        let v = sub(q, *a);
        let off = sub(v, scale(along, (dot(v, along) / len2).clamp(0., 1.)));
        dot(off, off) <= LOOSE * LOOSE
    })
}
