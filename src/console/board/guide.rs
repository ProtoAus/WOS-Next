// SPDX-License-Identifier: GPL-2.0-or-later
//! Coaching is a separate strip, never a fabricated time or a recording row.
use super::{Board, Hit, Rect};
use crate::{
    console::Console,
    play::{
        Game,
        finder::{Mode, Target},
    },
};
use wosnext::commands::Map;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Guide {
    pub stages: usize,
    pub shown: Option<Target>,
    pub camera: Mode,
    pub searching: bool,
    pub paused: bool,
    pub slow: bool,
}
impl Guide {
    pub fn height(self) -> f32 {
        if self.stages == 0 {
            0.
        } else if self.shown.is_some() {
            76.
        } else {
            40.
        }
    }
    pub fn selected(self, h: Hit) -> bool {
        matches!(h,Hit::Guide(i) if i>=8 && Mode::ALL.get(i-8)==Some(&self.camera))
    }
}
impl Board {
    pub fn sync_guide(&mut self, level: &str, g: &Game) {
        let f = &g.finder;
        let stages = Map::named(level)
            .filter(|_| g.course.is_some())
            .map_or(0, |m| m.stages as usize);
        let guide = Guide {
            stages,
            shown: f.target,
            camera: f.camera,
            searching: f.searching(),
            paused: f.paused,
            slow: f.speed() == 0.5,
        };
        if self.guide != guide {
            let resize = self.guide.height() != guide.height();
            self.guide = guide;
            if resize {
                self.layout(self.panel);
            } else {
                self.touch();
            }
        }
    }
    fn target(&self) -> Option<Target> {
        match self.legs.get(self.leg)?.leg {
            (0, 0) => Some(Target::Main),
            (0, s) if s <= self.guide.stages => Some(Target::Stage(s)),
            (b, 0) => Some(Target::Bonus(b)),
            _ => None,
        }
    }
    pub fn guide_buttons(&self) -> Vec<(Rect, Hit, String)> {
        if self.guide.stages == 0 {
            return Vec::new();
        }
        let [x, y, w, h] = self.panel;
        let top = y + h - super::FOOTER - self.guide.height() + 4.;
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
        if target != g.shown
            && let Some(n) = target
        {
            add(0, 146., format!("Find line: {}", n.label()));
        }
        if let Some(route) = g.shown {
            add(1, 69., if g.searching { "Cancel" } else { "Hide" }.into());
            add(2, 148., format!("Practise {}", route.label()));
            if !g.searching {
                add(3, 80., if g.paused { "Resume" } else { "Pause" }.into());
                add(4, 53., if g.slow { "1x" } else { "0.5x" }.into());
                add(5, 69., "Replay".into());
            }
            let each = ((right - left - 20.) / 5.).min(110.);
            for (i, mode) in Mode::ALL.into_iter().enumerate() {
                buttons.push((
                    [left + i as f32 * (each + 5.), top + 36., each, 28.],
                    Hit::Guide(8 + i),
                    mode.label().to_owned(),
                ));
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
            "c" if self.guide.shown.is_some() => return Hit::Guide(6),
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
    pub(crate) fn finder_menu(&mut self) {
        if self.visible {
            self.toggle();
        }
        self.show_scores(true, true);
    }
    pub(super) fn guide_action(&mut self, i: usize) {
        let g = self.board.guide;
        match i {
            0 => {
                if let Some(n) = self.board.target() {
                    self.actions.push_back(format!("surfline {}", n.token()));
                }
            }
            1 => self.actions.push_back("surfline off".into()),
            2 if g.shown.is_some() => {
                self.actions.push_back("guide_practice".into());
            }
            3 => self.actions.push_back("surfline pause".into()),
            4 => self.actions.push_back("surfline slow".into()),
            5 => self.actions.push_back("surfline replay".into()),
            6 => self.actions.push_back("surfline camera next".into()),
            8..=12 => self
                .actions
                .push_back(format!("surfline camera {}", Mode::ALL[i - 8].id())),
            _ => return,
        }
        if matches!(i, 0 | 2 | 5 | 6 | 8..=12) {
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
    fn route_buttons_match_selected_row_and_expose_all_cameras() {
        let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        g.course = Some(fixture());
        let mut c = Console::new("surf_anubis", false);
        c.finder_menu();
        c.board.sync_guide(&c.level, &g);
        c.board.sync(&g);
        c.board.pick_leg(0);
        assert_eq!(c.board.target(), Some(Target::Main));
        c.guide_action(0);
        assert_eq!(c.actions.pop_front().as_deref(), Some("surfline main"));
        c.board.guide.shown = Some(Target::Stage(2));
        for (i, mode) in Mode::ALL.iter().enumerate() {
            c.finder_menu();
            let hit = Hit::Guide(i + 8);
            assert!(c.board.guide_buttons().iter().any(|(_, h, _)| *h == hit));
            c.guide_action(i + 8);
            assert_eq!(
                c.actions.pop_front(),
                Some(format!("surfline camera {}", mode.id()))
            );
        }
        c.finder_menu();
        c.board.pick_leg(c.board.legs.len() - 1);
        let (track, stage) = c.board.legs[c.board.leg].leg;
        assert!(track > 0 && stage == 0);
        c.guide_action(0);
        assert_eq!(c.actions.pop_front(), Some(format!("surfline b{track}")));
    }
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
        c.board.guide.shown = Some(Target::Stage(2));
        c.guide_action(2);
        assert_eq!(c.actions.pop_front().as_deref(), Some("guide_practice"));
        assert!(c.actions.is_empty());
    }
}
