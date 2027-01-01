// SPDX-License-Identifier: GPL-2.0-or-later
//! Contact landmarks on one timed stage, including stages with prior context.
use super::{Run, seconds};
use surflab::{adviser, landmarks};
use wosnext::{commands::Route, simulation::Player};

impl Run {
    // Inclusive, zero-based command indices. Finish and departure are both
    // observed samples; their difference, not the sample count, is the time.
    fn bounds(&self, stage: Route, last: usize) -> Option<(usize, usize)> {
        if stage == self.route {
            return Some((last.checked_sub(self.ticks as usize)?, last));
        }
        let part = self.splits.get(stage.start() - 1)?;
        let end = last.checked_sub((self.ticks - part.end) as usize)?;
        Some((end.checked_sub(part.timed as usize)?, end))
    }

    pub(super) fn describe(&self, stage: Route, frames: &[Player], gravity: f32) -> Option<String> {
        let (first, last) = self.bounds(stage, frames.len().checked_sub(1)?)?;
        let frames = &frames[first..=last];
        let rides = adviser::rides(frames, 0, gravity);
        let mut text = format!(
            "#{}, {stage}, samples {first}..{last}, {}: {} measured rides\n",
            self.id,
            seconds((last - first) as u32),
            rides.len()
        );
        landmarks::describe(&mut text, frames, &rides);
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finder::split;

    #[test]
    fn skip_prestrafe_context_and_gaps_but_include_departure_and_finish() {
        let stage = Route::stage(2).unwrap();
        let mut r = Run {
            id: 1,
            route: Route::MAIN,
            context: false,
            ticks: 30,
            splits: vec![
                split(0, 7, 7).unwrap(),
                split(7, 23, 11).unwrap(),
                split(23, 30, 5).unwrap(),
            ],
            detail: None,
        };
        assert_eq!(r.bounds(stage, 130), Some((112, 123)));
        r.route = stage;
        r.splits.clear();
        r.context = true;
        assert_eq!(r.bounds(stage, 130), Some((100, 130)));
        assert_eq!(r.bounds(stage, 29), None);
    }
}
