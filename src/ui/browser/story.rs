// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::console::browser::story::{Action, MEDALS, Mission, STORY};
use crate::ui::Colour;

pub(super) const METAL: [Colour; 5] = [
    DIM,
    [0.91, 0.62, 0.44, 1.],
    [0.82, 0.86, 0.96, 1.],
    GOLD,
    MINT,
];
fn route(m: &Mission) -> String {
    let name = route_name((m.track as u16, 0), false);
    if m.fog {
        format!("{name}  /  Max fog")
    } else {
        name
    }
}
fn remaining(at: u64, from: u64, to: u64) -> String {
    if at >= to {
        return "Ended".into();
    }
    let (label, seconds) = if at < from {
        ("Starts in", from - at)
    } else {
        ("Ends in", to - at)
    };
    let min = seconds.div_ceil(60);
    if min >= 1440 {
        format!("{label} {}d {}h", min / 1440, min / 60 % 24)
    } else {
        format!("{label} {}h {}m", min / 60, min % 60)
    }
}
impl Ui {
    pub(super) fn mission_page(&mut self, b: &Browser, look: Look, invited: bool) {
        let l = &b.layout;
        let s = l.scale;
        let story = &b.story;
        let book = b.book();
        self.menu_panel(l.left, l.header(), look);
        self.menu_panel(l.detail, l.header(), look);
        self.section(l.left, l.header(), s, TABS[b.page], PAGES[b.page]);
        if let Some((action, rect)) = b.profile_button() {
            self.menu_chip(
                b,
                Hit::Mission(action),
                rect,
                if action == Action::Back {
                    "Back"
                } else {
                    "Clear rider"
                },
                false,
            );
        }
        for (i, label) in ["Missions", "Top 100"].into_iter().enumerate() {
            self.menu_chip(
                b,
                Hit::Mission(Action::Standings(i == 1)),
                b.mission_tab(i == 1),
                label,
                story.standings == (i == 1),
            );
        }
        let strip @ [x, _, w, h] = b.chapter_strip();
        let status = &story.public.status[b.page - STORY];
        if !b.ladders_enabled() {
            self.label(
                x,
                mid(strip, 16. * s),
                16. * s,
                DIM,
                "Public ladders are offline",
            );
            self.section(l.detail, l.header(), s, Mark::Book, "Medals & times");
            self.clipped(
                [l.detail[0] + 15. * s, mid(strip, 16. * s)],
                16. * s,
                ICE,
                "Go online to see published missions.",
                l.detail[2] - 30. * s,
            );
            return;
        }
        if story.standings {
            self.label(x + 6., mid(strip, 16. * s), 16. * s, ICE, "Select a rider");
            self.align_right(x + w - 6., mid(strip, 15. * s), 15. * s, GOLD, "Trophies");
            for (i, leader) in book
                .leaders
                .iter()
                .enumerate()
                .skip(story.leader_first)
                .take(l.rows)
            {
                let r = row(l.list, i - story.leader_first, l.rows);
                let [x, _, w, _] = r;
                let y = mid(r, 16. * s);
                self.row(
                    r,
                    story.public.profile == leader.who,
                    b.hover == Hit::Mission(Action::Leader(i)),
                );
                self.label(x + 8. * s, y, 14. * s, DIM, &format!("#{}", i + 1));
                let d = (r[3] - 6.).min(31. * s);
                self.portrait(
                    b,
                    [x + 49. * s, r[1] + (r[3] - d) * 0.5, d, d],
                    &leader.name,
                    Some(&leader.who),
                );
                self.clipped(
                    [x + 58. * s + d, y],
                    16. * s,
                    INK,
                    &leader.name,
                    w - 122. * s - d,
                );
                self.align_right(
                    x + w - 10. * s,
                    y,
                    16. * s,
                    GOLD,
                    &leader.points.to_string(),
                );
            }
            if book.leaders.is_empty() && book.current().is_some() {
                self.label(
                    x + 6.,
                    l.list[1] + 28. * s,
                    15. * s,
                    DIM,
                    "No standings yet",
                );
            }
        } else if let Some(chapter) = book.current() {
            for right in [false, true] {
                self.menu_chip(
                    b,
                    Hit::Mission(Action::Chapter(right)),
                    b.chapter_control(right),
                    if right { ">" } else { "<" },
                    false,
                );
            }
            let label = format!(
                "{:02} / {:02}    {}",
                book.chapter + 1,
                book.chapters.len(),
                chapter.title
            );
            self.clipped(
                [x + h + 10. * s, mid(strip, 16. * s)],
                16. * s,
                if chapter.locked { GOLD } else { ICE },
                &label,
                w - 2. * h - 20. * s,
            );
            for (i, m) in chapter
                .levels
                .iter()
                .enumerate()
                .skip(book.first)
                .take(l.rows)
            {
                let r = row(l.list, i - book.first, l.rows);
                let [x, y, w, h] = r;
                let cy = y + h / 2.;
                let active = book.selected == i;
                self.row(r, active, b.hover == Hit::Mission(Action::Level(i)));
                let th = (h - 14. * s).min(82. * s).min(w * 0.13);
                let pic = [x + 8. * s, cy - th / 2., th * 16. / 9., th];
                if let Some(slot) = b.course_map(m).and_then(|map| b.tile(map)) {
                    self.menu_image(pic, slot, 5.);
                } else {
                    self.rect(pic[0], pic[1], pic[2], th, 5., WELL);
                    self.title(
                        [pic[0] + pic[2] * 0.5, cy + 6. * s],
                        17. * s,
                        ICE,
                        &format!("{:02}", m.number),
                        true,
                    );
                }
                let tx = pic[0] + pic[2] + 12. * s;
                let right = x + w - 10. * s;
                let width = right - tx;
                let name = if m.map.is_empty() {
                    "Coming soon"
                } else {
                    &m.map
                };
                self.clipped(
                    [tx, cy - 4. * s],
                    17. * s,
                    if active { ICE } else { INK },
                    name,
                    width,
                );
                let state = if m.earned > 0 {
                    MEDALS[m.earned]
                } else if m.finished {
                    "Finished"
                } else if chapter.locked {
                    "Locked"
                } else if !m.timed {
                    "Untimed"
                } else if !m.active(story.at) {
                    "Closed"
                } else {
                    ""
                };
                let y = cy + 18. * s;
                self.align_right(right, y, 14. * s, METAL[m.earned], state);
                self.clipped(
                    [tx, y],
                    14. * s,
                    DIM,
                    &route(m),
                    width - self.width(14. * s, state) - 5.,
                );
            }
        }
        let Some(m) = book.mission() else {
            let msg = if !status.is_empty() {
                status
            } else if book.current().is_some() {
                "No published missions"
            } else {
                "Reading WOS..."
            };
            self.clipped(
                [l.detail[0] + 15. * s, l.detail[1] + 30. * s],
                17. * s,
                ICE,
                msg,
                l.detail[2] - 30. * s,
            );
            return;
        };
        self.mission_detail(b, m, invited);
    }

    fn mission_detail(&mut self, b: &Browser, m: &Mission, invited: bool) {
        let l = &b.layout;
        let s = l.scale;
        let book = b.book();
        let [x, y, w, _] = l.detail;
        let left = x + 15. * s;
        let width = w - 30. * s;
        let right = left + width;
        let name = if m.map.is_empty() {
            "Coming soon"
        } else {
            &m.map
        };
        self.clipped(
            [left, y + l.header() * 0.5 + 7. * s],
            20. * s,
            INK,
            name,
            width,
        );
        let top = y + l.header();
        let mut line = format!("{:02}    /    {}", m.number, route(m));
        if let Some((from, to)) = m.window {
            line.push_str(&format!("    /    {}", remaining(b.story.at, from, to)));
        } else if let Some(map) = b.course_map(m) {
            if map.tier != 0 {
                line.push_str(&format!("    /    Tier {}", map.tier));
            }
            if let Some(n) = map.stages.filter(|&n| n > 1 && m.track == 0) {
                line.push_str(&format!("    /    {n} stages"));
            }
        }
        self.clipped([left, top + 23. * s], 15. * s, ICE, &line, width);
        let public = &b.story.public;
        let status = &public.status[b.page - STORY];
        let subtitle = if !status.is_empty() {
            status.clone()
        } else if !book.player.is_empty() {
            let rank = book
                .rank
                .map_or_else(|| "Unranked".into(), |r| format!("Ladder #{r}"));
            format!(
                "{}    /    {rank}    /    {} trophies",
                book.player, book.trophies
            )
        } else if let Some(c) = book.current().filter(|c| c.locked) {
            format!("Chapter requires {} trophies", c.bar)
        } else if m.earned > 0 {
            format!("{} earned", MEDALS[m.earned])
        } else {
            "".into()
        };
        let mut cursor = top + 35. * s;
        if !subtitle.is_empty() {
            let mut inset = 0.;
            if !book.player.is_empty() {
                self.portrait(
                    b,
                    [left, cursor, 22. * s, 22. * s],
                    &book.player,
                    public.avatar(),
                );
                inset = 30. * s;
            }
            self.clipped(
                [left + inset, cursor + 16. * s],
                15. * s,
                ICE,
                &subtitle,
                width - inset,
            );
            cursor += 30. * s;
        }
        let button = b.mission_button();
        let bottom = button[1] - 10. * s;
        let show_times = m.timed && b.web && b.course_map(m).is_some_and(|map| map.public);
        let goals = m.goals.len().max(1);
        let gap = if show_times { 12. * s } else { 0. };
        let headers = if show_times { 2. } else { 1. };
        let head = 30. * s;
        let space = (bottom - cursor - headers * head - gap).max(0.);
        let count = if show_times { 3 } else { 0 };
        let step = (space / (goals + count) as f32).min(80. * s);
        self.rect(left, cursor, width, 1., 0., HOVER);
        self.label(left, cursor + 21. * s, 15. * s, ICE, "Medal targets");
        self.align_right(right, cursor + 21. * s, 14. * s, DIM, "Best medal counts");
        cursor += head;
        if m.goals.is_empty() {
            self.label(
                left,
                cursor + 19. * s,
                15. * s,
                DIM,
                "No medal targets published",
            );
        }
        for (i, goal) in m.goals.iter().enumerate() {
            let top = cursor + i as f32 * step;
            let cy = top + (step - 3.) * 0.5;
            let earned = m.earned >= goal.points;
            let metal = if goal.live || earned {
                METAL[goal.points]
            } else {
                DIM
            };
            self.rect(
                left,
                top,
                width,
                step - 3.,
                5.,
                if earned { SELECTED } else { WELL },
            );
            let d = (step * 0.46).min(18. * s);
            self.rect(left + 9. * s, cy - d / 2., d, d, d / 2., metal);
            if !earned {
                self.rect(
                    left + 9. * s + 2.,
                    cy - d / 2. + 2.,
                    d - 4.,
                    d - 4.,
                    d / 2.,
                    WELL,
                );
            }
            self.label(
                left + 35. * s,
                cy + 5. * s,
                14. * s,
                metal,
                MEDALS[goal.points],
            );
            let prize = match (goal.live, goal.points) {
                (false, _) => "Inactive".to_owned(),
                (true, 1) => "1 trophy".to_owned(),
                (true, n) => format!("{n} trophies"),
            };
            self.align_right(right - 9. * s, cy + 5. * s, 14. * s, metal, &prize);
            let label = if goal.text.is_empty() {
                "-"
            } else {
                &goal.text
            };
            let x = left + 105. * s;
            let avail = right - x - self.width(14. * s, &prize) - 21. * s;
            let size = if self.width(15. * s, label) <= avail || step > 42. * s {
                15. * s
            } else {
                13. * s
            };
            let colour = if !goal.live {
                DIM
            } else if earned {
                MINT
            } else {
                INK
            };
            if step > 42. * s
                && self.width(size, label) > avail
                && let Some((cut, _)) = label
                    .match_indices(' ')
                    .take_while(|(i, _)| self.width(size, &label[..*i]) <= avail)
                    .last()
            {
                self.clipped([x, cy - 3. * s], size, colour, &label[..cut], avail);
                self.clipped([x, cy + 14. * s], size, colour, &label[cut + 1..], avail);
            } else {
                self.clipped([x, cy + 5. * s], size, colour, label, avail);
            }
        }
        if show_times {
            cursor += goals as f32 * step + gap;
            self.rect(left, cursor, width, 1., 0., HOVER);
            self.label(
                left,
                cursor + 21. * s,
                15. * s,
                ICE,
                "All-time route leaders",
            );
            self.align_right(right, cursor + 21. * s, 14. * s, DIM, "WOS  /  Clean");
            cursor += head;
            self.route_leaders(b, [left, cursor, width, step]);
        }
        let play = b.mission_map(invited);
        let download = b.download_button(invited);
        let hit = if b.status == Connection::Disconnected {
            Hit::Retry
        } else {
            Hit::Load
        };
        if !b.story.standings {
            self.menu_chip(
                b,
                hit,
                button,
                download.as_deref().or(play.err()).unwrap_or("Play map"),
                download.is_some() || play.is_ok(),
            );
        }
        let tail = if let Some(c) = book.current().filter(|c| c.locked) {
            format!("Requires {} trophies", c.bar)
        } else if !m.timed {
            "No WOS timer".into()
        } else {
            "Medals awarded in WOS".into()
        };
        #[cfg(feature = "menu-web")]
        let tail = public.map_result(b.page - STORY).unwrap_or(&tail);
        let inset = if b.story.standings {
            0.
        } else {
            button[2] + 12. * s
        };
        self.clipped(
            [left + inset, mid(button, 14. * s)],
            14. * s,
            DIM,
            &tail,
            width - inset,
        );
    }

    fn route_leaders(&mut self, b: &Browser, [x, y, w, step]: Rect) {
        let s = b.layout.scale;
        let rows = match b.mission_times() {
            Some(Ok(page)) if !page.rows.is_empty() => &page.rows,
            other => {
                let label = match other {
                    Some(Err(_)) => "Route times unavailable",
                    Some(Ok(_)) => "No ranked times yet",
                    None => "Loading route times...",
                };
                self.label(x, y + 20. * s, 15. * s, DIM, label);
                return;
            }
        };
        for (i, r) in rows.iter().take(3).enumerate() {
            let top = y + i as f32 * step;
            let cy = top + (step - 3.) / 2.;
            let d = (step - 8. * s).min(34. * s);
            let metal = METAL[4 - r.rank.clamp(1, 3) as usize];
            self.rect(x, top, w, step - 3., 5., WELL);
            self.label(
                x + 9. * s,
                cy + 5. * s,
                15. * s,
                metal,
                &format!("#{}", r.rank),
            );
            self.portrait(
                b,
                [x + 42. * s, cy - d / 2., d, d],
                &r.name,
                r.avatar.as_ref(),
            );
            let time = clock(r.ms);
            self.clipped(
                [x + 52. * s + d, cy + 5. * s],
                16. * s,
                INK,
                &r.name,
                w - 74. * s - d - self.width(16. * s, &time),
            );
            self.align_right(x + w - 9. * s, cy + 5. * s, 16. * s, metal, &time);
        }
    }
}
