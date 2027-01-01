// SPDX-License-Identifier: GPL-2.0-or-later
//! Find a faster stretch actually flown in one other main, not a sum of PBs.
use super::gain::gain;
use std::cmp::Reverse;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Line {
    pub first: usize, // zero-based boundary before the stretch
    pub end: usize,   // exclusive stage bound
    pub gain: u32,
}

impl Line {
    pub fn rank(self) -> (u32, Reverse<usize>, Reverse<usize>) {
        (
            self.gain,
            Reverse(self.end - self.first),
            Reverse(self.first),
        )
    }
}

/// Strictly increasing cumulative end ticks, one entry per stage, without
/// the implicit zero. A boundary includes the gap *before* its stage. Among
/// equal gains prefer the shortest stretch, then the earliest one.
pub fn find(reference: &[u32], other: &[u32]) -> Option<Line> {
    assert_eq!(reference.len(), other.len());
    let (mut first, mut a0, mut b0) = (0, 0, 0);
    let mut best = None;
    for (i, (&a, &b)) in reference.iter().zip(other).enumerate() {
        let end = i + 1;
        let gain = gain(a0, a, b0, b);
        // Drop a non-positive prefix: keeping it cannot improve any future
        // gain. On equality, the later start gives a shorter stretch.
        if gain == 0 {
            (first, a0, b0) = (end, a, b);
        } else {
            let line = Line { first, end, gain };
            if best.is_none_or(|old: Line| line.rank() > old.rank()) {
                best = Some(line);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_real_middle_line_even_in_a_slower_run() {
        let pick = find(&[2, 10, 13], &[8, 11, 16]).unwrap();
        assert_eq!((pick.first, pick.end, pick.gain), (1, 2, 5));
        assert_eq!(find(&[1, 2], &[1, 2]), None);
        assert_eq!(find(&[2, 3], &[3, 5]), None);
        assert_eq!(find(&[3, 6, 9], &[3, 5, 8]).unwrap().first, 1);
    }

    #[test]
    fn compare_every_interval_on_short_courses() {
        // All pairs of 5-stage runs with 1..=3 ticks per stage.
        let ends = |mut seed: usize| {
            let mut total = 0;
            [0u32; 5].map(|_| {
                total += (seed % 3 + 1) as u32;
                seed /= 3;
                total
            })
        };
        for a in (0..243).map(ends) {
            for b in (0..243).map(ends) {
                let mut expected = None;
                for n in 1..=5 {
                    for first in 0..=5 - n {
                        let end = first + n;
                        let elapsed =
                            |t: [u32; 5]| t[end - 1] - if first == 0 { 0 } else { t[first - 1] };
                        let gain = elapsed(a).saturating_sub(elapsed(b));
                        if gain > expected.map_or(0, |p: Line| p.gain) {
                            expected = Some(Line { first, end, gain });
                        }
                    }
                }
                assert_eq!(find(&a, &b), expected);
            }
        }
    }
}
