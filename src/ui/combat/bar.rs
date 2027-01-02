// SPDX-License-Identifier: GPL-2.0-or-later
//! The top of the picture: the clock between the two sides and everybody's
//! portrait. With a bomb about, a mark on whoever holds it, on whoever it is
//! after and on whoever hit it last.
use super::*;

/// What the bomb has to do with somebody.
#[derive(Clone, Copy, Default)]
pub(super) struct Marks {
    /// The share of their time to serve that is left.
    pub holds: Option<f32>,
    pub hunted: bool,
    pub hit: bool,
}
impl Match<'_> {
    pub(super) fn marks(&self, who: u32) -> Marks {
        let Some(o) = self.bomb().filter(|_| self.s.mode == Mode::Bomb) else {
            return Marks::default();
        };
        if o.state == Flight::Held {
            let all = o.deadline_ms.saturating_sub(o.since_ms).max(1);
            let left = o.deadline_ms.saturating_sub(self.s.now_ms);
            let part = (left as f32 / all as f32).min(1.);
            let share = if self.s.phase == Phase::Freeze {
                1.
            } else {
                part
            };
            return Marks {
                holds: (o.target == who).then_some(share),
                ..Default::default()
            };
        }
        let flies = matches!(o.state, Flight::Flying | Flight::Latched);
        Marks {
            holds: None,
            hunted: flies && o.target == who,
            hit: flies && o.owner == who,
        }
    }
    /// Who is on a side, or everybody in a free-for-all, the best first.
    pub(super) fn order(&self, team: u8) -> Vec<&Rider> {
        let mut all: Vec<_> = self.s.riders.iter().collect();
        if self.s.ffa {
            all.sort_by_key(|r| (std::cmp::Reverse((r.wins, r.kos)), r.deaths, r.id));
        } else {
            all.retain(|r| r.team == team);
            all.sort_by_key(|r| r.id);
        }
        all
    }
}

impl Ui {
    /// Where it ends, downwards.
    pub(super) fn match_bar(&mut self, m: &Match) -> f32 {
        let k = self.grain();
        let w = self.screen[0];
        let x = (w * 0.5).round();
        let (y, h, gap) = ((10. * k).round(), (46. * k).round(), 5. * k);
        let left = m.left();
        let wide = 96. * k;
        self.rect(x - wide * 0.5, y, wide, h, 8. * k, WELL);
        let base = y + h * 0.5 + 11. * k;
        match m.s.phase {
            Phase::Warmup => self.title([x, y + h * 0.5 + 6. * k], 16. * k, DIM, "WARM-UP", true),
            phase => {
                let hurry = phase == Phase::Live && left < 30;
                let dark = hurry && m.s.now_ms % 1000 < 500;
                let col = match phase {
                    Phase::Live if dark => ALERT,
                    Phase::Live => INK,
                    _ => DIM,
                };
                self.digits(x, base, 31. * k, col, left)
            }
        }
        let mut out = wide * 0.5 + gap;
        if !m.s.ffa {
            let box_ = 50. * k;
            for (team, at) in [(1, x - out - box_), (2, x + out)] {
                self.rect(at, y, box_, h, 8. * k, shade(tint(team), 0.5));
                let n = m.s.score[usize::from(team) - 1].to_string();
                self.text(at + box_ * 0.5, base, 31. * k, WHITE, &n, true, true);
            }
            out += box_ + gap;
        }
        out += 4. * k;
        let room = w * 0.5 - out - 12. * k;
        let (one, two) = if m.s.ffa {
            let all = m.order(0);
            let (a, b) = all.split_at(all.len().div_ceil(2));
            (a.to_vec(), b.to_vec())
        } else {
            (m.order(1), m.order(2))
        };
        let best = one.first().map_or(0, |r| r.wins);
        for (riders, right) in [(one, false), (two, true)] {
            let n = riders.len().max(1) as f32;
            let d = (room / n - gap).clamp(h * 0.5, h).floor();
            let start = if right {
                x + out
            } else {
                x - out - n * (d + gap) + gap
            };
            for (i, r) in riders.iter().enumerate() {
                let at = [
                    (start + i as f32 * (d + gap)).round(),
                    y + ((h - d) * 0.5).round(),
                ];
                self.badge(m, r, at, d, best);
            }
        }
        // Under the clock: the round, and how often the bomb was sent back.
        let mut below = y + h + 17. * k;
        if m.s.phase != Phase::Warmup && m.s.round > 0 {
            let line = format!("ROUND {}", m.s.round);
            let dark = [0., 0., 0., 0.75];
            for (dx, dy) in [(1., 1.), (-1., 1.), (0., 2.)] {
                self.text(x + dx, below + dy, 14. * k, dark, &line, false, true);
            }
            self.text(x, below, 14. * k, INK, &line, false, true);
            below += 6. * k;
        }
        if let Some(o) = m.bomb().filter(|o| o.hits > 0 && o.state != Flight::Held) {
            let px = 24. * k;
            let line = o.hits.to_string();
            let wide = 50. * k + self.display_width(px, &line) + if o.hot { 22. * k } else { 0. };
            let (left, tall) = (x - wide * 0.5, 32. * k);
            let col = if o.hot { EMBER } else { INK };
            self.rect(left, below, wide, tall, 8. * k, WELL);
            self.mark(
                Mark::Bat,
                [left + 21. * k, below + tall * 0.5],
                22. * k,
                WOOD,
            );
            self.text(
                left + 38. * k,
                below + tall * 0.5 + px * 0.35,
                px,
                col,
                &line,
                true,
                false,
            );
            if o.hot {
                let at = [left + wide - 17. * k, below + tall * 0.5];
                self.mark(Mark::Flame, at, 21. * k, EMBER);
            }
            below += tall;
        }
        below.max(y + h + 30. * k)
    }

    /// One portrait and what belongs to it.
    fn badge(&mut self, m: &Match, r: &Rider, [x, y]: [f32; 2], d: f32, best: u16) {
        let k = self.grain();
        let marks = m.marks(r.id);
        let pulse = 0.5 + 0.5 * (m.time() * 11.).sin();
        let mut frame = |t: f32, col| {
            let round = d * 0.17 + t;
            self.rect(x - t, y - t, d + 2. * t, d + 2. * t, round, col)
        };
        if let Some(part) = marks.holds {
            frame(3.5 * k, alpha(GOLD, 0.7 + 0.3 * pulse.max(1. - part)));
        } else if marks.hunted {
            frame(3.5 * k, alpha(ALERT, 0.55 + 0.45 * pulse));
        } else if r.id == m.me {
            frame((2. * k).max(1.5), alpha(WHITE, 0.92));
        }
        self.face(m, r, [x, y], d);
        let ink = m.ink(r.id);
        let lit = if r.alive { 1. } else { 0.35 };
        let mut under = y + d + 4. * k;
        self.rect(x, under, d, (3. * k).max(2.), 1.5 * k, alpha(ink, lit));
        under += 6. * k;
        if m.s.ffa && r.wins > 0 {
            let col = if r.wins == best { GOLD } else { INK };
            let line = r.wins.to_string();
            self.text(
                x + d * 0.5,
                under + 12. * k,
                16. * k,
                col,
                &line,
                true,
                true,
            );
            under += 17. * k;
        }
        let size = 23. * k;
        let mid = under + size * 0.5;
        if let Some(part) = marks.holds {
            self.mark(Mark::Bomb, [x + d * 0.5, mid], size, GOLD);
            let col = if part < 0.35 { ALERT } else { GOLD };
            let (y, t) = (under + size + 3. * k, 4. * k);
            self.rect(x, y, d, t, 2. * k, alpha(WELL, 0.9));
            self.rect(x, y, d * part, t, 2. * k, col);
            return;
        }
        let both = marks.hunted && marks.hit;
        let shift = if both { size * 0.55 } else { 0. };
        if marks.hunted {
            self.mark(Mark::Aim, [x + d * 0.5 - shift, mid], size, ALERT);
        }
        if marks.hit {
            self.mark(Mark::Bat, [x + d * 0.5 + shift, mid], size, WOOD);
        }
    }
}
