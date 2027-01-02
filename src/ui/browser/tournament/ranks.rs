// SPDX-License-Identifier: GPL-2.0-or-later
//! Rankings, and who won the tournament that just ended.
use super::*;
use crate::{
    console::browser::tournament::ranks::{change, ordinal},
    ui::Colour,
};
use surf_rooms::cup::ladder::{Entry, Medal, Standings, medal};

pub(in crate::ui) fn medal_ink(m: Medal) -> Colour {
    match m {
        Medal::Gold => [1., 0.80, 0.29, 1.],
        Medal::Silver => [0.82, 0.86, 0.96, 1.],
        Medal::Bronze => [0.86, 0.54, 0.34, 1.],
    }
}
const MEDALS: [Medal; 3] = [Medal::Gold, Medal::Silver, Medal::Bronze];

impl Ui {
    pub(super) fn cup_ranking(&mut self, b: &Browser, ranks: &Standings, p: &Panel) {
        let s = b.layout.scale;
        let title = match ranks.players {
            1 => "Rankings  /  1 player".into(),
            n => format!("Rankings  /  {n} players"),
        };
        self.section(p.roster, b.layout.header(), s, Mark::Medal, &title);
        let own = p.standing(0);
        let [x, y, w, h] = own;
        self.rect(x, y, w, h, 6. * s, SELECTED);
        let line = mid(own, 17. * s);
        if let Some(name) = &b.cup.ranks.naming {
            let text = format!("Your name:  {name}_");
            self.clipped([x + 14. * s, line], 17. * s, INK, &text, w * 0.55);
            let hint = "Enter  Save    Esc  Cancel";
            self.align_right(x + w - 14. * s, line, 14. * s, DIM, hint);
        } else if let Some(me) = &ranks.me {
            let button = if me.guest { 126. * s } else { 0. };
            self.standing(b, me, [x, y, w - button, h], true);
        } else {
            let text = "Finish a tournament to get a rating.";
            self.clipped([x + 14. * s, line], 15. * s, DIM, text, w - 28. * s);
        }
        let rows = ranks.top.iter().skip(b.cup.first).take(p.rows);
        for (i, e) in rows.enumerate() {
            let rect = p.standing(i + 1);
            let mine = ranks.me.as_ref().is_some_and(|me| me.rank == e.rank);
            self.row(rect, mine, false);
            self.standing(b, e, rect, mine);
        }
        if ranks.top.is_empty() {
            let [_, top, _, _] = p.standing(1);
            self.empty(
                [x, top, w, p.list[1] + p.list[3] - top],
                Mark::Medal,
                "Nobody is ranked yet",
                "The first finished tournament between two or more players starts the list.",
                s,
            );
        }
        let problem = &b.cup.ranks.problem;
        if !problem.is_empty() {
            let [x, y, _, h] = p.panel_button(0);
            self.label(x + 8. * s, y - h * 0.25, 14. * s, GOLD, problem);
        }
    }

    fn standing(&mut self, b: &Browser, e: &Entry, rect: Rect, mine: bool) {
        let [x, _, w, _] = rect;
        let s = b.layout.scale;
        let line = mid(rect, 16. * s);
        let podium = e.rank.checked_sub(1).and_then(|i| MEDALS.get(i as usize));
        let rank = match e.rank {
            0 => "-".into(),
            n => format!("#{n}"),
        };
        let ink = podium.map_or(DIM, |m| medal_ink(*m));
        self.label(x + 12. * s, line, 16. * s, ink, &rank);
        let right = x + w - 14. * s;
        self.align_right(right, line, 17. * s, INK, &e.rating.to_string());
        // In a narrow window the number of cups goes first, then the medals.
        let mut edge = right - 62. * s;
        if w > 430. * s {
            for (m, n) in MEDALS.into_iter().zip(e.medals).rev() {
                let (icon, text) = if n > 0 {
                    (medal_ink(m), INK)
                } else {
                    (alpha(DIM, 0.3), DIM)
                };
                let left = edge - 24. * s;
                self.label(left, line, 14. * s, text, &n.to_string());
                self.mark(Mark::Medal, [left - 11. * s, line - 5. * s], 17. * s, icon);
                edge -= 52. * s;
            }
        }
        if w > 560. * s {
            let cups = match e.cups {
                1 => "1 cup".into(),
                n => format!("{n} cups"),
            };
            self.align_right(edge - 8. * s, line, 14. * s, DIM, &cups);
            edge -= 84. * s;
        }
        let start = x + 62. * s;
        let name = b.ranked_name(e);
        let size = 16. * s;
        let colour = if mine { SEA } else { INK };
        self.clipped([start, line], size, colour, name, edge - start - 8. * s);
        // Two people can look alike. Only one of them has a linked account.
        let after = start + self.width(size, name) + 9. * s;
        if e.guest && name != e.name && after + 40. * s < edge {
            self.label(after, line, 12. * s, DIM, "guest");
        }
    }

    /// False on a server that does not say who came where.
    pub(super) fn cup_podium(&mut self, b: &Browser, m: &Match, area: Rect) -> bool {
        let s = b.layout.scale;
        let mut racers: Vec<_> = m
            .riders
            .iter()
            .filter(|r| r.seated)
            .filter_map(|r| Some((r, b.cup_racer(r.id).filter(|p| p.place > 0)?)))
            .collect();
        if racers.is_empty() {
            return false;
        }
        racers.sort_by_key(|(_, p)| p.place);
        let n = racers.len();
        let height = (area[3] / n as f32).min(52. * s);
        for (i, (r, p)) in racers.into_iter().enumerate() {
            let top = area[1] + i as f32 * height;
            let rect = [area[0], top, area[2], height - 4. * s];
            let [x, y, w, h] = rect;
            let mine = r.id == b.cup.me();
            self.rect(x, y, w, h, 6. * s, if mine { SELECTED } else { WELL });
            let line = mid(rect, 17. * s);
            let won = medal(p.place, n);
            if let Some(m) = won {
                let d = (30. * s).min(h);
                self.mark(Mark::Medal, [x + 24. * s, y + h * 0.5], d, medal_ink(m));
            }
            let ink = won.map_or(DIM, medal_ink);
            self.label(x + 46. * s, line, 17. * s, ink, ordinal(p.place));
            let d = (h - 8. * s).min(34. * s);
            let icon = [x + 92. * s, y + (h - d) * 0.5, d, d];
            self.portrait(b, icon, &r.name, b.room_avatar(&r.name));
            let right = x + w - 14. * s;
            let mut edge = right;
            if let (Some(e), Some(gain)) = (&p.entry, p.change) {
                self.align_right(right, line, 17. * s, INK, &e.rating.to_string());
                let colour = match gain {
                    1.. => MINT,
                    0 => DIM,
                    _ => GOLD,
                };
                edge = right - 58. * s;
                self.align_right(edge, line, 16. * s, colour, &change(p));
                edge -= 52. * s;
            }
            let start = icon[0] + d + 12. * s;
            let name = b.cup_name(r);
            let colour = if mine { SEA } else { INK };
            self.clipped([start, line], 17. * s, colour, name, edge - start - 8. * s);
        }
        true
    }
}
