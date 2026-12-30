// SPDX-License-Identifier: GPL-2.0-or-later
//! The path of the feet, one point every second tick. Only a picture: no
//! timing, loading or checking ever reads it.
use crate::scene::{V, add, dot, scale};

/// 12 minutes of constant motion. The line of a save is no longer: its oldest
/// quarter goes. That of a watched run always is all of it.
pub const POINTS: usize = 24_000;
/// A long line is drawn in stretches of this many points.
const PART: usize = 64;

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
    }

    /// Not above POINTS, for a line that belongs to a save.
    pub fn shorten(&mut self) {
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

    /// The same line in stretches. Each begins where the one before it ends.
    pub fn parts(&self) -> Vec<Self> {
        let mut track = Track::default();
        let mut breaks = self.breaks.iter().map(|&b| b as usize).peekable();
        for (i, &p) in self.points.iter().enumerate() {
            let mut jumped = false;
            while breaks.next_if(|&b| b <= i).is_some() {
                jumped = true;
            }
            track.point(p, jumped && i > 0);
        }
        track.end(None);
        track.parts
    }

    /// Each point with the next, but for the breaks.
    pub fn pairs(&self) -> Vec<[V; 2]> {
        let mut breaks = self.breaks.iter().map(|&b| b as usize).peekable();
        let mut out = Vec::with_capacity(self.points.len());
        for (i, p) in self.points.array_windows::<2>().enumerate() {
            while breaks.next_if(|&b| b <= i).is_some() {}
            if breaks.peek() != Some(&(i + 1)) {
                out.push(*p);
            }
        }
        out
    }
}

/// Fewer segments, nowhere further than `loose` from the ones given: a
/// straight stretch needs one, not dozens. `most`: how many one may replace.
pub fn joined(segments: &[[V; 2]], loose: f32, most: usize) -> Vec<[V; 2]> {
    let mut out = vec![];
    let mut points = vec![];
    let mut rest = segments;
    while let [[a, b], more @ ..] = rest {
        points.clear();
        points.extend([*a, *b]);
        let mut n = 0;
        for [from, to] in more.iter().take(most - 1) {
            let on = *from == points[n + 1] && {
                points.push(*to);
                straight(&points, loose)
            };
            if !on {
                break;
            }
            n += 1;
        }
        out.push([*a, points[n + 1]]);
        rest = &more[n..];
    }
    out
}

fn straight(p: &[V], loose: f32) -> bool {
    let [a, .., b] = p else { return true };
    let along = sub(*b, *a);
    let len2 = dot(along, along).max(1e-6);
    p.iter().all(|&q| {
        let v = sub(q, *a);
        let off = sub(v, scale(along, (dot(v, along) / len2).clamp(0., 1.)));
        dot(off, off) <= loose * loose
    })
}

/// A line of any length, in stretches that do not change once they are there.
#[derive(Default)]
pub struct Track {
    pub parts: Vec<Line>,
    open: Line,
}
impl Track {
    /// One that begins so many ticks later.
    pub fn from(ticks: u32) -> Self {
        let mut out = Self::default();
        out.open.ticks = ticks;
        out
    }
    /// Once per tick, as Line::fly.
    pub fn fly(&mut self, pos: V, jumped: bool) {
        self.open.fly(pos, jumped);
        self.close(PART);
    }
    fn point(&mut self, pos: V, jumped: bool) {
        if jumped {
            self.open.breaks.push(self.open.points.len() as u32);
        }
        self.open.points.push(pos);
        self.close(PART);
    }
    /// Nothing follows. `pos`: end exactly here.
    pub fn end(&mut self, pos: Option<V>) {
        if let Some(pos) = pos {
            self.open.reach(pos);
        }
        self.close(1);
        self.open = Line::default();
    }
    fn close(&mut self, most: usize) {
        if self.open.points.len() > most {
            let next = Line {
                points: self.open.points.last().copied().into_iter().collect(),
                breaks: vec![],
                ticks: self.open.ticks,
            };
            self.parts.push(std::mem::replace(&mut self.open, next));
        }
    }
}
