// SPDX-License-Identifier: GPL-2.0-or-later
//! Scroll in rows, but draw, clip and pick at the same rounded pixel edges.
use super::Rect;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
pub struct Scroll {
    pub position: f32,
    target: f32,
    last: Option<Instant>,
}
impl Scroll {
    /// Warm just beyond the viewport, favouring the direction of travel.
    pub fn nearby(self, count: usize, rows: usize) -> impl Iterator<Item = usize> {
        let start = self.first();
        let end = self.range(count, rows).end;
        let before = [start.checked_sub(1), start.checked_sub(2)];
        let after = [Some(end), Some(end + 1)];
        let indices = if self.target < self.position {
            [before[0], before[1], after[0]]
        } else {
            [after[0], after[1], before[0]]
        };
        indices.into_iter().flatten().filter(move |&i| i < count)
    }
    pub fn first(self) -> usize {
        self.position as usize
    }
    pub fn range(self, count: usize, page: usize) -> std::ops::Range<usize> {
        let n = page + usize::from(self.position.fract() > 0.);
        self.first()..(self.first() + n).min(count)
    }
    pub fn row(self, [x, y, w, h]: Rect, page: usize, index: usize) -> Rect {
        let step = h / page.max(1) as f32;
        let edge = |i: usize| ((i as f32 - self.position) * step).round();
        let top = edge(index);
        [x, y + top, w, edge(index + 1) - top]
    }
    pub fn jump(&mut self, position: f32) {
        self.position = position;
        self.target = position;
        self.last = None;
    }
    pub fn clamp(&mut self, max: usize) {
        self.position = self.position.min(max as f32);
        self.target = self.target.min(max as f32);
    }
    pub fn reveal(&mut self, i: usize, page: usize) {
        let target = self
            .position
            .clamp((i + 1).saturating_sub(page) as f32, i as f32);
        if (self.position - target).abs() <= page as f32 && target != self.position {
            self.target = target;
            self.last.get_or_insert_with(Instant::now);
        } else {
            self.jump(target);
        }
    }
    pub fn by(&mut self, rows: f32, max: usize) {
        if !rows.is_finite() || rows == 0. {
            return;
        }
        // Reversing direction should brake immediately, not finish queued steps.
        if (self.target - self.position) * rows < 0. {
            self.target = self.position;
        }
        self.target = (self.target + rows).clamp(0., max as f32);
        if self.position != self.target {
            self.last.get_or_insert_with(Instant::now);
        }
    }
    pub fn advance(&mut self, now: Instant) -> bool {
        let Some(last) = self.last else { return false };
        let dt = now.saturating_duration_since(last).as_secs_f32();
        self.last = Some(now);
        let old = self.position;
        // ~95% in 125 ms, independent of input/render frequency. Stop exactly
        // at rest so the cached menu doesn't keep rebuilding for subpixels.
        self.position = self.target + (old - self.target) * (-24. * dt).exp();
        if (self.target - self.position).abs() < 0.002 || dt > 0.35 {
            self.jump(self.target);
        }
        self.position != old
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn smooth_at_any_frame_rate_then_idle() {
        for hz in [30, 60, 144, 240] {
            let mut list = Scroll::default();
            list.by(3., 10);
            let start = list.last.unwrap();
            for frame in 1..=hz {
                let old = list.position;
                list.advance(start + Duration::from_secs_f32(frame as f32 / hz as f32));
                assert!(list.position >= old && list.position <= 3.);
                if frame == 1 {
                    assert!(list.position > 0. && list.position < 3.);
                }
            }
            assert_eq!(list.position, 3.);
            assert!(!list.advance(start + Duration::from_secs(2)));
        }
    }
    #[test]
    fn trackpad_reverse_resize_and_bounds() {
        let mut list = Scroll::default();
        list.by(0.1, 10);
        list.advance(list.last.unwrap() + Duration::from_millis(20));
        assert!(list.position > 0. && list.position < 0.1);
        list.by(8., 10);
        list.by(-1., 10);
        assert_eq!(list.target, 0.);
        list.by(500., 10);
        assert_eq!(list.target, 10.);
        list.clamp(0);
        assert_eq!((list.position, list.target), (0., 0.));
        list.by(f32::NAN, 10);
        assert_eq!(list.target, 0.);
    }
}
