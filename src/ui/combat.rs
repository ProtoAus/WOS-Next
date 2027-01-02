// SPDX-License-Identifier: GPL-2.0-or-later
//! What a match puts on your screen. Who is still in and whom the bomb is
//! after stands at the top (bar.rs), what you hold at the bottom left; the
//! middle stays free. Nothing here says how far off the bomb is.
use super::{Colour, DIM, GOLD, ICE, INK, Ui, WELL, alpha, marks::Mark};
use crate::{
    combat::{Knock, Picture},
    console::browser::Browser,
    video::View,
};
use surf_rooms::{
    Client,
    arena::{Flight, Kind, Mode, Object, Phase, Rider, Snapshot, Weapon},
};
mod bar;
mod board;
mod feed;
pub(crate) use feed::STAYS;
#[cfg(test)]
mod tests;

const RED: Colour = [1., 0.43, 0.29, 1.];
const BLUE: Colour = [0.34, 0.7, 1., 1.];
const GREEN: Colour = [0.39, 0.98, 0.68, 1.];
const ALERT: Colour = [1., 0.22, 0.17, 1.];
const WOOD: Colour = [0.97, 0.76, 0.5, 1.];
const EMBER: Colour = [1., 0.48, 0.13, 1.];
const BONE: Colour = [0.94, 0.93, 0.89, 1.];
const WHITE: Colour = [1.; 4];

fn tint(team: u8) -> Colour {
    match team {
        1 => RED,
        2 => BLUE,
        _ => INK,
    }
}
fn side(team: u8) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        _ => "DRAW",
    }
}
/// The same colour, darker.
fn shade(c: Colour, k: f32) -> Colour {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}
fn weapon(w: Weapon) -> (Mark, &'static str) {
    match w {
        Weapon::Bat => (Mark::Bat, "BAT"),
        Weapon::Stick => (Mark::Stick, "STICK"),
        Weapon::Lance => (Mark::Lance, "LANCE"),
    }
}

/// A match as somebody sees it.
pub(crate) struct Match<'a> {
    pub s: &'a Snapshot,
    pub me: u32,
    pub client: Option<&'a Client>,
    pub browser: Option<&'a Browser>,
    pub view: &'a View,
    /// The board is open.
    pub scores: bool,
    pub picture: Picture,
    /// How long this phase has been on, in ms.
    pub since: u32,
    /// The kinds of `hitboxes` that are drawn.
    pub boxes: u8,
}
impl<'a> Match<'a> {
    fn raw(&self, who: u32) -> &'a str {
        let known = self.client.and_then(|c| {
            // The roster is everyone else.
            let other = c.members().iter().find(|p| p.id() == who);
            other
                .map(|m| m.name())
                .or(c.name().filter(|_| who == self.me))
        });
        known.unwrap_or("Rider")
    }
    fn name(&self, who: u32) -> &'a str {
        let raw = self.raw(who);
        self.browser.map_or(raw, |b| b.display_name(raw))
    }
    fn photo(&self, who: u32) -> Option<usize> {
        let b = self.browser?;
        b.avatar(b.room_avatar(self.raw(who))?)
    }
    /// Their side, or in a free-for-all their own colour.
    fn ink(&self, who: u32) -> Colour {
        let Some(r) = self.s.rider(who) else {
            return INK;
        };
        if !self.s.ffa {
            return tint(r.team);
        }
        let [shell, _] = crate::rider::arena::colours(0, who, true);
        let part = |shift: u32| {
            let v = (shell >> shift & 255) as f32 / 255.;
            v + (1. - v) * 0.14
        };
        [part(16), part(8), part(0), 1.]
    }
    fn bomb(&self) -> Option<&Object> {
        self.s.objects.iter().find(|o| o.kind == Kind::Bomb)
    }
    /// Seconds that only have to keep moving.
    fn time(&self) -> f32 {
        (self.s.now_ms % 1_000_000) as f32 * 0.001
    }
    fn left(&self) -> u32 {
        let ms = self.s.until_ms.saturating_sub(self.s.now_ms);
        ms.div_ceil(1000)
    }
}

impl Ui {
    fn notice(&mut self, y: f32, col: Colour, line: &str) {
        let x = self.screen[0] * 0.5;
        let size = if self.screen[0] < 640. { 13. } else { 16. };
        let w = self.width(size, line) + 28.;
        self.rect(x - w * 0.5, y - 20., w, 29., 7., WELL);
        self.text(x, y, size, col, line, true, true);
    }
    /// As much of it as there is room for.
    fn fit<'a>(&self, size: f32, text: &'a str, room: f32) -> &'a str {
        let mut end = text.len();
        while end > 0 && self.width(size, &text[..end]) > room {
            end = text[..end].char_indices().next_back().map_or(0, |(i, _)| i);
        }
        &text[..end]
    }
    /// How large everything is: one on a screen of 1080 lines.
    fn grain(&self) -> f32 {
        (self.screen[1] / 1080.).clamp(0.62, 2.2)
    }
    /// A clock whose colon is there at every size.
    fn digits(&mut self, x: f32, base: f32, px: f32, col: Colour, seconds: u32) {
        let [m, s] = [(seconds / 60).to_string(), format!("{:02}", seconds % 60)];
        let [a, b] = [&m, &s].map(|t| self.display_width(px, t));
        let gap = px * 0.34;
        let left = x - (a + gap + b) * 0.5;
        self.text(left, base, px, col, &m, true, false);
        self.text(left + a + gap, base, px, col, &s, true, false);
        let d = (px * 0.13).max(2.);
        for y in [0.17, 0.5] {
            let x = left + a + (gap - d) * 0.5;
            self.rect(x, base - px * y - d * 0.5, d, d, d * 0.3, col);
        }
    }
    /// Somebody's picture, `d` wide. Out: dark under a skull. Dizzy: a star.
    fn face(&mut self, m: &Match, r: &Rider, [x, y]: [f32; 2], d: f32) {
        let ink = m.ink(r.id);
        let round = d * 0.17;
        self.rect(x, y, d, d, round, shade(ink, 0.42));
        if let Some(slot) = m.photo(r.id) {
            let style = [4., slot as f32, round, 0.];
            self.quad([x, y, d, d], [0., 0., 1., 1.], WHITE, style);
        } else {
            let name = m.name(r.id);
            let first = name.chars().find(|c| c.is_ascii_alphanumeric());
            let letter = first.unwrap_or('?').to_ascii_uppercase().to_string();
            let px = d * 0.6;
            self.title([x + d * 0.5, y + d * 0.71], px, WHITE, &letter, true);
        }
        let mid = [x + d * 0.5, y + d * 0.5];
        if !r.alive {
            self.rect(x, y, d, d, round, [0.02, 0.025, 0.04, 0.7]);
            self.mark(Mark::Skull, mid, d * 0.66, alpha(BONE, 0.9));
        } else if r.dizzy_until > m.s.now_ms {
            self.rect(x, y, d, d, round, [0.1, 0.07, 0., 0.45]);
            self.mark(Mark::Star, mid, d * 0.7, GOLD);
        }
    }

    pub(crate) fn combat<'a>(
        &mut self,
        m: &Match,
        feed: impl DoubleEndedIterator<Item = &'a Knock>,
    ) {
        let Some(r) = m.s.rider(m.me) else { return };
        let [w, h] = self.screen;
        let k = self.grain();
        let below = self.match_bar(m);
        self.match_feed(m, feed);
        if m.scores {
            self.match_board(m);
            return;
        }
        self.headline(m);
        self.box_key(m);
        match m.picture {
            Picture::Replay { killer, victim } => {
                let line = if killer == 0 {
                    format!("KO REPLAY    /    {}    /    Click to skip", m.name(victim))
                } else {
                    let (a, b) = (m.name(killer), m.name(victim));
                    format!("KO REPLAY    /    {a} on {b}    /    Click to skip")
                };
                self.notice(h - 48., GOLD, &line);
                return;
            }
            Picture::Down(killer) => {
                let line = if killer == 0 {
                    "KNOCKED OUT".into()
                } else {
                    format!("KNOCKED OUT BY {}", m.name(killer))
                };
                self.notice(h - 48., GOLD, &line);
                return;
            }
            _ => {}
        }
        if !r.alive {
            let line = if m.s.phase == Phase::Warmup {
                "Knocked out  /  Respawning".into()
            } else if let Picture::Watching(who) = m.picture {
                format!(
                    "Watching {}    /    Click: next    /    You play next round",
                    m.name(who)
                )
            } else {
                "You play next round".into()
            };
            self.notice(h - 48., ICE, &line);
            return;
        }
        self.pockets(m, r);
        let (x, y) = (w * 0.5, h * 0.5);
        let col = if r.ready_ms > m.s.now_ms { GOLD } else { INK };
        self.rect(x - 3., y - 3., 6., 6., 3., WELL);
        self.rect(x - 2., y - 2., 4., 4., 2., col);
        if r.dizzy_until > m.s.now_ms {
            let left = (r.dizzy_until - m.s.now_ms) as f32 / 1000.;
            self.notice(h - 78., GOLD, &format!("DIZZY   {left:.1}s"));
            return;
        }
        if m.s.mode == Mode::Bomb {
            self.hunted(m);
        } else if m.s.phase == Phase::Warmup {
            let line = "M1 Swing    /    M2 Toss    /    M1 to hit the toss";
            self.notice(below + 34. * k, ICE, line);
        }
    }

    /// What the boxes in the picture are, one line for each kind that is on.
    fn box_key(&mut self, m: &Match) {
        const KINDS: [(Colour, &str, &str); 4] = [
            (
                [1., 0.23, 0.18, 1.],
                "Red",
                "hits: swings, hit balls, the bomb",
            ),
            ([0.27, 0.94, 0.49, 1.], "Green", "can be hit: every rider"),
            ([0.87, 0.9, 0.96, 1.], "White", "stops at walls"),
            ([1., 0.78, 0.23, 1.], "Yellow", "touch it to pick it up"),
        ];
        if m.boxes & 15 == 0 {
            return;
        }
        let k = self.grain();
        let (x, px, row) = (16. * k, 15. * k, 22. * k);
        let rows = (m.boxes & 15).count_ones() as f32;
        let hint = "F3 or type hitboxes to change";
        let wide = KINDS
            .iter()
            .map(|(_, name, what)| self.width(px, name).max(56. * k) + self.width(px, what))
            .fold(self.width(px * 0.9, hint), f32::max)
            + 50. * k;
        let tall = (rows + 1.) * row + 14. * k;
        let mut y = self.screen[1] * 0.5 - tall * 0.5;
        self.rect(x, y, wide, tall, 9. * k, WELL);
        y += 7. * k;
        for (i, (col, name, what)) in KINDS.iter().enumerate() {
            if m.boxes >> i & 1 == 0 {
                continue;
            }
            let base = y + row * 0.5 + px * 0.36;
            let side = 11. * k;
            let (bx, by) = (x + 12. * k, y + (row - side) * 0.5);
            self.rect(bx, by, side, side, 2. * k, *col);
            self.rect(
                bx + 2. * k,
                by + 2. * k,
                side - 4. * k,
                side - 4. * k,
                1.,
                WELL,
            );
            self.text(x + 31. * k, base, px, *col, name, true, false);
            self.text(x + 92. * k, base, px, INK, what, false, false);
            y += row;
        }
        let base = y + row * 0.5 + px * 0.34;
        self.text(x + 12. * k, base, px * 0.9, DIM, hint, false, false);
    }

    /// 3, 2, 1, and who won: high in the picture, and soon gone again.
    fn headline(&mut self, m: &Match) {
        let [w, h] = self.screen;
        let (x, y) = (w * 0.5, h * 0.3);
        let since = m.since as f32 * 0.001;
        // Letters of this face come in these sizes only.
        let px = if self.grain() < 0.8 { 32. } else { 48. };
        let (line, col, a) = match m.s.phase {
            Phase::Freeze if m.left() > 0 => {
                let n = m.left();
                let part = 1. - (m.s.until_ms - m.s.now_ms) as f32 * 0.001 % 1.;
                let col = match n {
                    1 => [1., 0.95, 0.35, 1.],
                    2 => [1., 0.72, 0.2, 1.],
                    _ => [1., 0.45, 0.3, 1.],
                };
                let px = px * (2.1 - 0.5 * (part / 0.25).min(1.));
                let a = 1. - (part - 0.7).max(0.) * 2.;
                let mark = [x, y + px * 0.36];
                self.text(
                    mark[0],
                    mark[1] + 2.,
                    px,
                    [0., 0., 0., 0.5 * a],
                    &n.to_string(),
                    true,
                    true,
                );
                self.text(
                    mark[0],
                    mark[1],
                    px,
                    alpha(col, a),
                    &n.to_string(),
                    true,
                    true,
                );
                return;
            }
            Phase::Live if since < 1.1 => ("GO!".into(), GREEN, (1.1 - since) / 0.35),
            Phase::Result if since < 3.6 => {
                let a = ((3.6 - since) / 0.6).min(since * 6.);
                if m.s.ffa && m.s.champion != 0 {
                    let line = format!("{} WINS", m.name(m.s.champion));
                    (line, m.ink(m.s.champion), a)
                } else if m.s.winner == 0 {
                    ("DRAW".into(), INK, a)
                } else {
                    let line = format!("{} WINS", side(m.s.winner));
                    (line, tint(m.s.winner), a)
                }
            }
            _ => return,
        };
        let a = a.clamp(0., 1.);
        if m.s.phase == Phase::Result {
            let band = [x - w * 0.42, y - px * 1.15, w * 0.84, px * 2.3];
            self.quad(
                band,
                [-1., -1., 2., 2.],
                alpha(shade(col, 0.3), 0.85 * a),
                [5., 0., 0., 0.],
            );
        }
        let base = y + px * 0.36;
        self.text(
            x + 2.,
            base + 2.,
            px,
            [0., 0., 0., 0.6 * a],
            &line,
            true,
            true,
        );
        self.text(x, base, px, alpha(col, a), &line, true, true);
    }

    /// Your balls, and what you hold if it is not the bat.
    fn pockets(&mut self, m: &Match, r: &Rider) {
        const ROOM: usize = 5;
        let k = self.grain();
        let h = self.screen[1];
        let (x, tall) = (16. * k, 44. * k);
        let mut y = h - 18. * k - tall;
        let battle = m.s.mode == Mode::Battle && r.weapon != Weapon::Lance;
        if battle {
            let (d, gap) = (28. * k, 7. * k);
            let wide = 12. * k + ROOM as f32 * (d + gap) + 34. * k;
            self.rect(x, y, wide, tall, 9. * k, WELL);
            // The last one pops in.
            let new = m.s.now_ms.saturating_sub(r.pickup_ms);
            let pop = if r.pickup_ms != 0 && new < 240 {
                1. + 0.45 * (1. - new as f32 / 240.)
            } else {
                1.
            };
            for i in 0..ROOM {
                let c = [x + 12. * k + d * 0.5 + i as f32 * (d + gap), y + tall * 0.5];
                if i >= usize::from(r.balls) {
                    self.mark(Mark::Ball, c, d, alpha(DIM, 0.17));
                    continue;
                }
                let d = d * if i + 1 == usize::from(r.balls) {
                    pop
                } else {
                    1.
                };
                // Those on fire are thrown first.
                if i < usize::from(r.fires) {
                    self.quad(
                        [c[0] - d * 0.8, c[1] - d * 0.8, d * 1.6, d * 1.6],
                        [-1., -1., 2., 2.],
                        alpha(EMBER, 0.55),
                        [5., 0., 0., 0.],
                    );
                    // A ball like the others, in flames.
                    let up = [c[0], c[1] - d * 0.34];
                    self.mark(Mark::Flame, up, d * 1.5, EMBER);
                    self.mark(Mark::Flame, up, d * 1.05, [1., 0.8, 0.3, 1.]);
                    let (c, d) = ([c[0], c[1] + d * 0.1], d * 0.8);
                    self.mark(Mark::Ball, c, d, [1., 0.95, 0.86, 1.]);
                    self.mark(Mark::Seam, c, d, [0.82, 0.1, 0.12, 1.]);
                } else {
                    self.mark(Mark::Ball, c, d, [1., 0.97, 0.9, 1.]);
                    self.mark(Mark::Seam, c, d, [0.82, 0.1, 0.12, 1.]);
                }
            }
            let col = if r.balls == 0 { DIM } else { INK };
            let right = x + wide - 19. * k;
            self.text(
                right,
                y + tall * 0.5 + 9. * k,
                25. * k,
                col,
                &r.balls.to_string(),
                true,
                true,
            );
            y -= tall + 8. * k;
        }
        if r.weapon != Weapon::Bat {
            let (mark, name) = weapon(r.weapon);
            let px = 17. * k;
            let wide = 62. * k + self.title_width(px, name);
            self.rect(x, y, wide, tall, 9. * k, WELL);
            self.mark(mark, [x + 26. * k, y + tall * 0.5], 30. * k, WOOD);
            self.title(
                [x + 48. * k, y + tall * 0.5 + px * 0.36],
                px,
                GOLD,
                name,
                false,
            );
        }
    }

    /// It is after you: the edges of the picture turn red. Where it is, if
    /// you cannot see it: an arrow round the middle. Not how far.
    fn hunted(&mut self, m: &Match) {
        let Some(o) = m.bomb() else { return };
        if !matches!(o.state, Flight::Flying | Flight::Latched) {
            return;
        }
        let [w, h] = self.screen;
        let mine = o.target == m.me;
        let pulse = 0.5 + 0.5 * (m.time() * 9.).sin();
        if mine {
            let d = h * 0.17;
            let col = alpha(ALERT, 0.3 + 0.16 * pulse);
            for r in [
                [-d, -h * 0.25, d * 2., h * 1.5],
                [w - d, -h * 0.25, d * 2., h * 1.5],
                [-w * 0.25, -d, w * 1.5, d * 2.],
                [-w * 0.25, h - d, w * 1.5, d * 2.],
            ] {
                self.quad(r, [-1., -1., 2., 2.], col, [5., 0., 0., 0.]);
            }
        }
        let eye = super::lines::Eye::new(m.view, self.screen);
        let [x, y, ahead] = eye.of(o.pos);
        if ahead > 8. {
            let [px, py] = eye.point([x, y, ahead]);
            if (0. ..w).contains(&px) && (0. ..h).contains(&py) {
                return;
            }
        }
        let len = x.hypot(y);
        let way = if len < 0.01 {
            [0., 1.]
        } else {
            [x / len, -y / len]
        };
        let k = self.grain();
        let c = [w * 0.5 + way[0] * h * 0.2, h * 0.5 + way[1] * h * 0.17];
        let size = (if mine { 15. + 3. * pulse } else { 11. }) * k;
        let col = if o.target == 0 { GOLD } else { m.ink(o.target) };
        let at = |f: f32, s: f32| {
            [
                c[0] + way[0] * f * size - way[1] * s * size,
                c[1] + way[1] * f * size + way[0] * s * size,
            ]
        };
        for (wide, col) in [(7. * k, [0., 0., 0., 0.45]), (4. * k, col)] {
            for s in [-1., 1.] {
                self.stroke([at(0.7, 0.), at(-0.35, s * 0.95)], wide, col);
            }
        }
    }
}
