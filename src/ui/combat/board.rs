// SPDX-License-Identifier: GPL-2.0-or-later
//! The board. Two sides: red on top, the score in between, blue below. A
//! free-for-all: one list, the best first.
use super::*;

/// From the right: what stands in a column and how wide that is.
type Columns = Vec<(&'static str, f32)>;

impl Ui {
    pub(super) fn match_board(&mut self, m: &Match) {
        let s = m.s;
        let [w, h] = self.screen;
        let full = self.grain();
        let sides: &[u8] = if s.ffa { &[0] } else { &[1, 2] };
        let lines: usize = sides.iter().map(|&t| 1 + m.order(t).len().max(1)).sum();
        let band = if s.ffa { 0. } else { 76. };
        let tall = 2. * 16. + 50. + band + lines as f32 * 38. + 46.;
        // Under the portraits, and smaller before it is cut off.
        let top = 104. * full;
        let k = full.min((h - top - 10.) / tall).max(0.4);
        let wide = (if s.ffa { 860. } else { 820. } * k).min(w - 24.);
        let tall = tall * k;
        let x = ((w - wide) * 0.5).round();
        let y = top.max((h - tall) * 0.42).round();
        self.rect(0., 0., w, h, 0., [0., 0., 0., 0.38]);
        self.rect(
            x - 1.,
            y - 1.,
            wide + 2.,
            tall + 2.,
            13. * k,
            [1., 1., 1., 0.1],
        );
        self.rect(x, y, wide, tall, 12. * k, [0.055, 0.064, 0.09, 0.965]);
        let pad = 16. * k;
        let (left, right) = (x + pad, x + wide - pad);

        // What is played, where, and for how long still.
        let base = y + pad + 26. * k;
        let mode = match s.mode {
            Mode::Battle => "BATTLE SURF",
            Mode::Bomb => "BOMB SURF",
        };
        self.title([left, base], 28. * k, WHITE, mode, false);
        let at = left + self.title_width(28. * k, mode) + 14. * k;
        let line = if s.ffa {
            "Free for all   /   surf_courtyard"
        } else {
            "Red against blue   /   surf_courtyard"
        };
        self.label(at, base, 16. * k, DIM, line);
        if s.ffa || s.phase == Phase::Warmup {
            let line = self.round_line(m);
            self.align_right(right, base, 17. * k, INK, &line);
        }
        let mut y = y + pad + 50. * k;
        let row = 38. * k;
        for &team in sides {
            if team == 2 {
                self.score_band(m, [left, y, right - left, band * k], k);
                y += band * k;
            }
            y = self.side_rows(m, team, [left, y, right - left], row, k);
        }

        let votes = s.riders.iter().filter(|p| p.vote_ffa).count();
        let mine = s.rider(m.me).is_some_and(|r| r.vote_ffa);
        let base = y + 33. * k;
        self.rect(
            left,
            base - 19. * k,
            26. * k,
            26. * k,
            5. * k,
            alpha(GOLD, 0.2),
        );
        self.title([left + 13. * k, base], 17. * k, GOLD, "F", true);
        let line = if mine {
            "Vote for red against blue"
        } else {
            "Vote for free for all"
        };
        self.label(left + 36. * k, base, 16. * k, INK, line);
        let line = format!("{votes} of {} for free for all", s.riders.len());
        self.align_right(right, base, 16. * k, DIM, &line);
    }

    fn round_line(&self, m: &Match) -> String {
        let left = m.left();
        match m.s.phase {
            Phase::Warmup => "Warm-up".into(),
            _ => format!("Round {}   /   {}:{:02}", m.s.round, left / 60, left % 60),
        }
    }

    /// Between the two: who has won how many rounds.
    fn score_band(&mut self, m: &Match, [x, y, w, h]: [f32; 4], k: f32) {
        let (mid, c) = (x + w * 0.5, y + h * 0.5);
        self.rect(x, c - 1., w, 2., 0., [1., 1., 1., 0.07]);
        self.rect(mid - 176. * k, y, 352. * k, h, 0., [0.055, 0.064, 0.09, 1.]);
        for (team, dir) in [(1u8, -1.), (2, 1.)] {
            let n = m.s.score[usize::from(team) - 1].to_string();
            let (bw, bh) = (74. * k, 54. * k);
            let bx = mid + dir * 122. * k - bw * 0.5;
            self.rect(bx, c - bh * 0.5, bw, bh, 9. * k, shade(tint(team), 0.52));
            self.text(bx + bw * 0.5, c + 15. * k, 42. * k, WHITE, &n, true, true);
        }
        if m.s.phase == Phase::Warmup {
            self.title([mid, c + 6. * k], 17. * k, DIM, "WARM-UP", true);
            return;
        }
        let line = format!("ROUND {}", m.s.round);
        self.title([mid, c - 7. * k], 16. * k, DIM, &line, true);
        self.digits(mid, c + 21. * k, 26. * k, INK, m.left());
    }

    /// One block: its heading and a line for everybody on it.
    fn side_rows(&mut self, m: &Match, team: u8, [x, mut y, w]: [f32; 3], row: f32, k: f32) -> f32 {
        let s = m.s;
        let ink = if s.ffa { ICE } else { tint(team) };
        let mut riders = m.order(team);
        if !s.ffa {
            riders.sort_by_key(|r| (std::cmp::Reverse(r.kos), r.deaths, r.id));
        }
        let hits = if s.mode == Mode::Battle {
            "BALL"
        } else {
            "HITS"
        };
        let mut columns: Columns = vec![("PING", 66.), ("D", 58.), (hits, 66.), ("K", 58.)];
        if s.ffa {
            columns.push(("WINS", 70.));
        }
        let names = x + w - columns.iter().map(|c| c.1 * k).sum::<f32>() - 8. * k;

        let (inner, px) = (row - 3. * k, 15. * k);
        self.rect(x, y, w, inner, 6. * k, alpha(shade(ink, 0.36), 0.95));
        self.rect(x, y, 5. * k, inner, 2. * k, ink);
        let base = y + inner * 0.5 + 7. * k;
        let title = if s.ffa { "FREE FOR ALL" } else { side(team) };
        self.title([x + 15. * k, base], 21. * k, WHITE, title, false);
        let at = x + 29. * k + self.title_width(21. * k, title);
        let alive = riders.iter().filter(|r| r.alive).count();
        let line = format!("{alive} of {} standing", riders.len());
        self.label(at, base - k, px, alpha(INK, 0.85), &line);
        let mut right = x + w - 8. * k;
        for (head, wide) in &columns {
            let mid = right - wide * k * 0.5;
            self.text(mid, base - k, 14. * k, alpha(INK, 0.7), head, false, true);
            right -= wide * k;
        }
        y += row;
        if riders.is_empty() {
            let base = y + inner * 0.5 + 6. * k;
            self.label(x + 15. * k, base, 16. * k, DIM, "Nobody yet");
            return y + row;
        }
        let most = riders.iter().map(|r| r.kos).max().unwrap_or(0);
        for (i, r) in riders.iter().enumerate() {
            let (ink, me) = (m.ink(r.id), r.id == m.me);
            let back = match (me, r.alive) {
                (true, _) => alpha(ink, 0.24),
                (_, true) => [0.13, 0.148, 0.196, 0.85],
                _ => [0.08, 0.09, 0.118, 0.85],
            };
            self.rect(x, y, w, inner, 5. * k, back);
            if me {
                self.rect(x, y, 4. * k, inner, 2. * k, ink);
            }
            let mid = y + inner * 0.5;
            let base = (mid + 6. * k).round();
            let col = if r.alive { INK } else { alpha(DIM, 0.78) };
            let mut at = x + 12. * k;
            if s.ffa {
                // Their place, and their colour: the one on their armour.
                let first = i == 0 && r.wins > 0;
                let line = (i + 1).to_string();
                let gold = if first { GOLD } else { DIM };
                self.align_right(at + 20. * k, base, 16. * k, gold, &line);
                at += 30. * k;
                let lit = if r.alive { 1. } else { 0.4 };
                self.rect(
                    at,
                    y + 4. * k,
                    4. * k,
                    inner - 8. * k,
                    2. * k,
                    alpha(ink, lit),
                );
                at += 9. * k;
            }
            let d = inner - 6. * k;
            self.face(m, r, [at.round(), (y + 3. * k).round()], d.round());
            at += d + 11. * k;
            let status = if !r.alive {
                Some(("OUT", alpha(RED, 0.75)))
            } else if r.dizzy_until > s.now_ms {
                Some(("DIZZY", GOLD))
            } else {
                None
            };
            let marks = m.marks(r.id);
            let signs = [
                (marks.holds.is_some(), Mark::Bomb, GOLD),
                (marks.hunted, Mark::Aim, ALERT),
                (marks.hit, Mark::Bat, WOOD),
            ];
            let size = 21. * k;
            let extra = signs.iter().filter(|v| v.0).count() as f32 * size * 1.2
                + status.map_or(0., |v| self.width(13. * k, v.0) + 12. * k);
            let px = 19. * k;
            let name = self.fit(px, m.name(r.id), names - at - extra - 8. * k);
            self.label(at, base, px, col, name);
            at += self.width(px, name) + 12. * k;
            if let Some((line, col)) = status {
                self.label(at, base - k, 13. * k, col, line);
                at += self.width(13. * k, line) + 12. * k;
            }
            for (_, mark, col) in signs.into_iter().filter(|v| v.0) {
                self.mark(mark, [at + size * 0.5, mid], size, col);
                at += size * 1.2;
            }
            let mut right = x + w - 8. * k;
            for (head, wide) in &columns {
                let (n, col) = match *head {
                    "PING" => (r.ping, DIM),
                    "D" => (r.deaths, col),
                    "K" if r.kos == most && most > 0 && r.alive => (r.kos, GOLD),
                    "K" => (r.kos, col),
                    "WINS" if r.wins > 0 && r.alive => (r.wins, GOLD),
                    "WINS" => (r.wins, col),
                    _ => (r.hits, col),
                };
                let mid = right - wide * k * 0.5;
                self.text(mid, base, 18. * k, col, &n.to_string(), false, true);
                right -= wide * k;
            }
            y += row;
        }
        y
    }
}
