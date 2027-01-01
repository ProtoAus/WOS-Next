// SPDX-License-Identifier: GPL-2.0-or-later
//! Coaching is a separate strip, never a fabricated time or a recording row.
use super::{Board, Hit, Rect};
use crate::{console::Console, play::Game};
use wosnext::commands::Map;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Guide {
    pub stages: usize,
    pub current: usize,
    pub shown: usize,
    pub searching: bool,
    pub paused: bool,
    pub slow: bool,
}
impl Board {
    pub fn sync_guide(&mut self, level: &str, g: &Game) {
        let f = &g.finder;
        let current = g.course.as_ref().map(|c| c.attempt().leg().1).unwrap_or(1);
        let stages = Map::named(level)
            .filter(|_| g.course.is_some())
            .map_or(0, |m| m.stages as usize);
        let guide = Guide {
            stages,
            current,
            shown: f.stage,
            searching: f.searching(),
            paused: f.paused,
            slow: f.slow,
        };
        if self.guide != guide {
            let resize = self.guide.stages != stages;
            self.guide = guide;
            if resize {
                self.layout(self.panel);
            } else {
                self.touch();
            }
        }
    }
    fn target(&self) -> Option<usize> {
        let (track, stage) = self.legs.get(self.leg)?.leg;
        let stage = if stage == 0 {
            self.guide.current
        } else {
            stage
        };
        (track == 0 && (1..=self.guide.stages).contains(&stage)).then_some(stage)
    }
    pub fn guide_buttons(&self) -> Vec<(Rect, Hit, String)> {
        if self.guide.stages == 0 {
            return Vec::new();
        }
        let [x, y, w, h] = self.panel;
        let top = y + h - super::FOOTER - 36.;
        let left = x + super::INSET;
        let right = x + w - super::INSET;
        let g = self.guide;
        let mut buttons = vec![];
        let mut add = |i: usize, width: f32, label: String| {
            let a = buttons
                .last()
                .map_or(left, |(r, _, _): &(Rect, Hit, String)| r[0] + r[2] + 5.);
            if a + width <= right {
                buttons.push(([a, top, width, 28.], Hit::Guide(i), label));
            }
        };
        let target = self.target();
        if target != Some(g.shown)
            && let Some(n) = target
        {
            add(0, 126., format!("Find line  S{n}"));
        }
        if g.shown > 0 {
            add(1, 83., if g.searching { "Cancel" } else { "Hide" }.into());
            add(2, 122., format!("Practise S{}", g.shown));
            if !g.searching {
                add(3, 82., if g.paused { "Resume" } else { "Pause" }.into());
                add(4, 75., if g.slow { "1x" } else { "0.5x" }.into());
                add(5, 78., "Replay".into());
            }
        }
        buttons
    }
    pub(super) fn guide_key(&self, key: &str) -> Hit {
        let i = match key {
            "f" => 0,
            "h" => 1,
            "p" => 2,
            "space" => 3,
            "m" => 4,
            "r" => 5,
            _ => return Hit::None,
        };
        let hit = Hit::Guide(i);
        if self.guide_buttons().iter().any(|(_, h, _)| *h == hit) {
            hit
        } else {
            Hit::None
        }
    }
}
impl Console {
    pub(super) fn guide_action(&mut self, i: usize) {
        let g = self.board.guide;
        match i {
            0 => {
                if let Some(n) = self.board.target() {
                    self.actions.push_back(format!("surfline {n}"));
                }
            }
            1 => self.actions.push_back("surfline off".into()),
            2 if g.shown > 0 => {
                self.actions.push_back("guide_practice".into());
            }
            3 => self.actions.push_back("surfline pause".into()),
            4 => self.actions.push_back("surfline slow".into()),
            5 => self.actions.push_back("surfline replay".into()),
            _ => return,
        }
        if i == 0 || i == 2 || i == 5 {
            self.board.close();
            self.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{course::display_tests::fixture, video::Event};

    #[test]
    fn select_a_stage_with_no_recordings_and_practise_without_a_demo() {
        let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        g.course = Some(fixture());
        let mut c = Console::new("surf_anubis", false);
        c.run("+showscores");
        c.board.sync_guide(&c.level, &g);
        c.board.sync(&g);
        c.board.pick_leg(2);
        assert!(c.board.lines.is_empty());
        let (r, hit, _) = c.board.guide_buttons().remove(0);
        let [x, y, w, h] = r;
        assert_eq!(hit, Hit::Guide(0));
        let mut e = Event::sample(0, 6, "");
        (e.key, e.x, e.y, e.clicks) = (1, x + w / 2., y + h / 2., 1);
        c.event(&e);
        assert_eq!(c.actions.pop_front().as_deref(), Some("surfline 2"));
        assert!(!c.board.open);
        c.board.guide.shown = 2;
        c.guide_action(2);
        assert_eq!(c.actions.pop_front().as_deref(), Some("guide_practice"));
        assert!(c.actions.is_empty());
    }
}
