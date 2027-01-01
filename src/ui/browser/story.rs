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
        let [x, y, w, _] = l.left;
        self.menu_panel(l.left, l.header(), look);
        self.menu_panel(l.detail, l.header(), look);
        self.section(l.left, l.header(), s, TABS[b.page], PAGES[b.page]);
        let summary = if story.wos && book.player.is_empty() {
            "Public".into()
        } else if !story.wos && story.loading {
            "Reading times...".into()
        } else {
            format!("{} trophies", book.trophies)
        };
        self.align_right(
            x + w - 14. * s,
            y + l.header() * 0.5 + 6. * s,
            14. * s,
            GOLD,
            &summary,
        );
        for (i, label) in ["Practice", "WOS"].into_iter().enumerate() {
            self.menu_chip(
                b,
                Hit::Mission(Action::Source(i == 1)),
                part(l.find, i, 2),
                label,
                story.wos == (i == 1),
            );
        }
        if story.wos {
            self.menu_chip(
                b,
                Hit::Mission(Action::Standings),
                l.installed,
                if story.standings {
                    "Missions"
                } else {
                    "Top 100"
                },
                story.standings,
            );
        } else {
            self.text(
                l.installed[0] + l.installed[2] / 2.,
                mid(l.installed, 14. * s),
                14. * s,
                DIM,
                "This PC",
                false,
                true,
            );
        }
        if story.standings {
            self.label(
                l.filters[0] + 6.,
                mid(l.filters, 16. * s),
                16. * s,
                ICE,
                "Select a public profile",
            );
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
            if book.leaders.is_empty() {
                self.label(
                    x + 14. * s,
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
            let [x, _, w, h] = l.filters;
            let label = format!(
                "{:02} / {:02}    {}",
                book.chapter + 1,
                book.chapters.len(),
                chapter.title
            );
            self.clipped(
                [x + h + 10. * s, mid(l.filters, 16. * s)],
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
                let status =
                    if !story.wos && b.loaded() && b.course_map(m).is_none_or(|map| !map.installed)
                    {
                        "Not installed".into()
                    } else {
                        route(m)
                    };
                self.clipped(
                    [tx, y],
                    14. * s,
                    DIM,
                    &status,
                    width - self.width(14. * s, state) - 5.,
                );
            }
            if chapter.levels.is_empty() {
                self.label(
                    x + 8.,
                    l.list[1] + 26. * s,
                    15. * s,
                    DIM,
                    "No published missions",
                );
            }
        }
        if let Some(r) = b.chapter_links() {
            self.label(r[0], r[1] - 14. * s, 14. * s, DIM, "Chapters");
            for (i, c) in book.chapters.iter().enumerate() {
                let cell = part(r, i, book.chapters.len());
                let hit = Hit::Mission(Action::Jump(i));
                let selected = i == book.chapter;
                self.row(cell, selected, b.hover == hit);
                let [x, y, w, _] = cell;
                let complete = c.levels.iter().filter(|m| m.finished).count();
                self.clipped(
                    [x + 10. * s, y + 23. * s],
                    15. * s,
                    if selected { ICE } else { INK },
                    &c.title,
                    w - 16. * s,
                );
                let sub = if c.locked {
                    format!("{} trophies", c.bar)
                } else {
                    format!("{complete} / {} finished", c.levels.len())
                };
                self.clipped(
                    [x + 10. * s, y + 46. * s],
                    14. * s,
                    if complete == c.levels.len() {
                        MINT
                    } else {
                        DIM
                    },
                    &sub,
                    w - 16. * s,
                );
            }
        }
        self.mission_detail(b, invited);
    }

    fn mission_detail(&mut self, b: &Browser, invited: bool) {
        let l = &b.layout;
        let s = l.scale;
        let story = &b.story;
        let book = b.book();
        let [x, y, w, _] = l.detail;
        let left = x + 15. * s;
        let width = w - 30. * s;
        let m = book.mission();
        let name = match m {
            None if book.current().is_some() => "No published missions",
            None if story.public.status[b.page - STORY].is_empty() => "Reading WOS...",
            None => "WOS results",
            Some(m) if m.map.is_empty() => "Coming soon",
            Some(m) => &m.map,
        };
        self.clipped(
            [left, y + l.header() * 0.5 + 8. * s],
            21. * s,
            INK,
            name,
            width,
        );
        if l.play[1] - y > l.header() + 24. * s
            && let Some(m) = m
        {
            let mut line = format!("{:02}    /    {}", m.number, route(m));
            if story.wos
                && let Some((from, to)) = m.window
            {
                line.push_str(&format!("    /    {}", remaining(story.at, from, to)));
            } else if let Some(map) = b.course_map(m) {
                if map.tier != 0 {
                    line.push_str(&format!("    /    Tier {}", map.tier));
                }
                if let Some(count) = map.stages.filter(|&n| n > 1 && m.track == 0) {
                    line.push_str(&format!("    /    {count} stages"));
                }
            }
            self.clipped([left, y + l.header() + 18. * s], 15. * s, ICE, &line, width);
        }
        if story.wos {
            let id = &story.public.profile;
            let status = &story.public.status[b.page - STORY];
            let profile = if story.editing {
                format!("{}|", story.draft)
            } else if id.is_empty() {
                "View profile".into()
            } else {
                id.clone()
            };
            self.menu_chip(
                b,
                Hit::Mission(Action::Edit),
                l.play,
                &profile,
                story.editing,
            );
            if story.editing {
                self.menu_chip(b, Hit::Mission(Action::Apply), l.roster, "View", true);
            } else if !id.is_empty() {
                let label = if story.public.visiting() {
                    "Back"
                } else {
                    "Clear"
                };
                self.menu_chip(b, Hit::Mission(Action::Clear), l.roster, label, false);
            } else {
                self.menu_chip(
                    b,
                    Hit::Mission(Action::OpenBoard),
                    l.roster,
                    "Open board",
                    false,
                );
            }
            let next;
            let hint = if story.editing {
                "Paste profile link, public ID or lobby mark"
            } else if !status.is_empty() {
                "Showing last available results"
            } else if !book.player.is_empty() {
                next = match m.and_then(|m| m.goals.iter().find(|g| g.live && g.points > m.earned))
                {
                    Some(g) => format!("Next: {}    /    {}", MEDALS[g.points], g.text),
                    None if m.is_some_and(|m| m.earned > 0) => {
                        "All active medals earned".to_owned()
                    }
                    None => "No active goals".to_owned(),
                };
                &next
            } else if id.is_empty() {
                "Find your previous profile on the WOS board"
            } else {
                "Looking up profile..."
            };
            if l.play[1] - y > 94. * s {
                self.clipped([left, y + 81. * s], 15. * s, MINT, hint, width);
            }
        } else {
            if l.play[1] - y > 120. * s
                && let Some(m) = m
            {
                let goal = m.goals.iter().find(|g| g.points > m.earned);
                let target = match (goal, m.best) {
                    (Some(g), Some(best)) if g.under.is_some() => format!(
                        "{}    /    Save {}",
                        MEDALS[g.points],
                        clock(best - g.under.unwrap() + 1)
                    ),
                    (Some(g), _) => format!("{}    /    {}", MEDALS[g.points], g.text),
                    _ => "All medals earned".into(),
                };
                self.clipped([left, y + 91. * s], 16. * s, MINT, &target, width);
                for (i, g) in m.goals.iter().enumerate() {
                    let [x, y, w, h] = part([left, y + 105. * s, width, 5. * s], i, m.goals.len());
                    self.rect(
                        x,
                        y,
                        w - 4.,
                        h,
                        2.,
                        if g.points <= m.earned {
                            METAL[g.points]
                        } else {
                            HOVER
                        },
                    );
                }
            }
            let play = b.mission_map(invited);
            let hit = if b.status == Connection::Disconnected {
                Hit::Retry
            } else {
                Hit::Load
            };
            let download = b.download_button(invited);
            self.menu_chip(
                b,
                hit,
                l.play,
                download.as_deref().or(play.err()).unwrap_or("Play mission"),
                download.is_some() || play.is_ok(),
            );
            let best = m
                .and_then(|m| m.best)
                .map(|ms| format!("Best  {}", clock(ms)))
                .unwrap_or_else(|| "No clean time".into());
            self.clipped(
                [l.play[0] + l.play[2] + 12. * s, mid(l.play, 15. * s)],
                15. * s,
                ICE,
                &best,
                w - l.play[2] - 28. * s,
            );
        }
        let [_, y, _, h] = l.board;
        self.rect(left, y, width, 1., 0., HOVER);
        let mut inset = 0.;
        let header = if story.wos {
            let status = &story.public.status[b.page - STORY];
            if !status.is_empty() {
                status.clone()
            } else if !book.player.is_empty() {
                let rank = book
                    .rank
                    .map_or_else(|| "Unranked".into(), |r| format!("Ladder #{r}"));
                let d = 23. * s;
                self.portrait(
                    b,
                    [left, y + 9. * s, d, d],
                    &book.player,
                    story.public.avatar(),
                );
                inset = d + 7. * s;
                format!(
                    "{}    /    {rank}    /    {} trophies",
                    book.player, book.trophies
                )
            } else {
                "Medal requirements".into()
            }
        } else if let Some(c) = book.current().filter(|c| c.locked) {
            format!(
                "Locked  /  {} more trophies",
                c.bar.saturating_sub(book.trophies)
            )
        } else if let Some((from, to)) = m.and_then(|m| m.window) {
            format!("Weekly  /  {}", remaining(story.at, from, to))
        } else {
            "Clean finish  /  Main".into()
        };
        self.clipped(
            [left + inset, y + 26. * s],
            16. * s,
            ICE,
            &header,
            width - inset,
        );
        let Some(m) = m else { return };
        let step = ((h - 104. * s) / m.goals.len().max(1) as f32).min(72. * s);
        let start = y + 39. * s;
        for (i, g) in m.goals.iter().enumerate() {
            let top = start + step * i as f32;
            let earned = m.earned >= g.points;
            let metal = METAL[g.points];
            self.rect(
                left,
                top,
                width,
                step - 3.,
                5.,
                if earned { SELECTED } else { WELL },
            );
            let cy = top + step / 2. - 1.;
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
                MEDALS[g.points],
            );
            let label = if g.text.is_empty() {
                "Not active"
            } else {
                &g.text
            };
            let avail = width - 116. * s;
            let mut size = 15. * s;
            if step <= 42. * s {
                while size > 12. && self.width(size, label) > avail {
                    size -= 1.;
                }
            }
            let wrap = (step > 42. * s && self.width(size, label) > avail)
                .then(|| {
                    label
                        .match_indices(' ')
                        .take_while(|(i, _)| self.width(size, &label[..*i]) <= avail)
                        .last()
                })
                .flatten();
            let x = left + 108. * s;
            let colour = if !g.live {
                DIM
            } else if earned {
                MINT
            } else {
                INK
            };
            if let Some((i, _)) = wrap {
                self.clipped([x, cy - 3. * s], size, colour, &label[..i], avail);
                self.clipped([x, cy + 14. * s], size, colour, &label[i + 1..], avail);
            } else {
                self.clipped([x, cy + 5. * s], size, colour, label, avail);
            }
        }
        let tail = if !story.wos
            && b.page == STORY
            && let Some(next) = book.chapters.get(book.chapter + 1)
        {
            if next.locked {
                format!("Next chapter    {} / {} trophies", book.trophies, next.bar)
            } else {
                "Next chapter open    >".into()
            }
        } else if !story.wos {
            "Best medal counts. Clean times only.".into()
        } else if let Some(c) = book.current().filter(|c| c.locked) {
            format!("Chapter requires {} trophies", c.bar)
        } else if !m.timed {
            "No WOS timer on this mission".into()
        } else {
            if m.earned > 0 {
                format!("{} earned", MEDALS[m.earned])
            } else {
                "WOS goals".into()
            }
        };
        let inset = if story.wos {
            let play = b.mission_map(invited);
            let button = b.practice_button();
            let hit = if b.status == Connection::Disconnected {
                Hit::Retry
            } else {
                Hit::Load
            };
            let download = b.download_button(invited);
            self.menu_chip(
                b,
                hit,
                button,
                download
                    .as_deref()
                    .or(play.err())
                    .unwrap_or("Practice in Next"),
                download.is_some() || play.is_ok(),
            );
            button[2] + 12. * s
        } else {
            0.
        };
        #[cfg(feature = "menu-web")]
        let tail = if story.wos
            && let Some(result) = story.public.map_result(b.page - STORY)
        {
            result.to_owned()
        } else {
            tail
        };
        self.clipped(
            [left + inset, y + h - 24. * s],
            14. * s,
            DIM,
            &tail,
            width - inset,
        );
    }
}
