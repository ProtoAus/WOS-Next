// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Steam approval and the personal-records ledger. Only the visible
//! slice is drawn; the same panel and scroll geometry drive pointer input.
use super::*;
use crate::console::browser::account::{
    Account, COPY_CODE, EQUIP, Panel, SignIn, TABS, Tab,
    profile::{Problem, Relation},
};
mod tabs;

fn visible_count(range: std::ops::Range<usize>, total: usize) -> String {
    // The bitmap atlas is ASCII. A UTF-8 dash used to render as three '?'.
    if range.is_empty() {
        "0 records".to_string()
    } else {
        format!("{} - {} of {total}", range.start + 1, range.end)
    }
}

impl Ui {
    pub(super) fn account_page(&mut self, b: &Browser, look: Look) {
        use crate::console::browser::story::{MEDALS, STORY};
        let l = &b.layout;
        let s = l.scale;
        let p = &b.story.public;
        let records = || {
            if b.account.pin.is_some() {
                "Show link code   F11"
            } else if b.account.linked.is_some() {
                "My records   F11"
            } else if b.account.can_link() {
                "Link Steam   F11"
            } else {
                "Steam & records   F11"
            }
        };
        for i in 0..2 {
            let rect = b.progress_panel(i);
            let [x, y, w, h] = rect;
            let left = x + 16. * s;
            let width = w - 32. * s;
            let right = left + width;
            let book = &p.books[i];
            let hover = b.hover == Hit::Page(STORY + i);
            self.menu_panel(rect, l.header(), look);
            self.section(
                rect,
                l.header(),
                s,
                super::TABS[STORY + i],
                PAGES[STORY + i],
            );
            if i == 1 && b.account.enabled {
                let caption = records();
                let r @ [x, y, w, h] = b.records_button();
                let px = (15. * s).min(15. * (w - 16.) / self.width(15., caption));
                self.rect(x, y, w, h, 7. * s, SEA);
                self.text(
                    x + w / 2.,
                    mid(r, px),
                    px,
                    style::DEEP,
                    caption,
                    false,
                    true,
                );
            } else if self.link_chip(b, rect) {
            } else if i == 0
                && let Some(player) = p.books.iter().find(|a| !a.player.is_empty())
            {
                let d = 30. * s;
                self.portrait(
                    b,
                    [right - d, y + (l.header() - d) * 0.5, d, d],
                    &player.player,
                    p.avatar(),
                );
                self.clipped(
                    [x + 175. * s, y + l.header() * 0.5 + 5. * s],
                    15. * s,
                    ICE,
                    &player.player,
                    w - 231. * s,
                );
            } else {
                self.align_right(
                    right,
                    y + l.header() * 0.5 + 6. * s,
                    15. * s,
                    if hover { MINT } else { DIM },
                    "View  >",
                );
            }
            if !b.ladders_enabled() {
                self.label(
                    left,
                    y + 86. * s,
                    17. * s,
                    DIM,
                    "Public ladders are offline",
                );
                continue;
            }
            let guest = p.profile.is_empty();
            if book.chapters.is_empty() || book.player.is_empty() && !guest {
                if guest {
                    let (icon, title, detail) = if i == 0 {
                        (
                            Mark::Book,
                            "Chapter progress",
                            if b.account.linked.is_some() {
                                "My records > My progress"
                            } else {
                                "Every clean finish on this PC counts."
                            },
                        )
                    } else {
                        (
                            Mark::Calendar,
                            "Event standings",
                            "See your rank and medal targets.",
                        )
                    };
                    let middle = y + 0.5 * h + 12. * s;
                    let center = left + width * 0.5;
                    self.mark(icon, [center, middle - 61. * s], 45. * s, ICE);
                    self.text(center, middle - 4. * s, 20. * s, INK, title, false, true);
                    self.text(center, middle + 23. * s, 15. * s, DIM, detail, false, true);
                    self.text(
                        center,
                        middle + 65. * s,
                        15. * s,
                        SEA,
                        "Browse ladder  >",
                        false,
                        true,
                    );
                    continue;
                }
                let status = if p.status[i].is_empty() {
                    "Reading WOS..."
                } else {
                    &p.status[i]
                };
                self.clipped([left, y + 78. * s], 15. * s, DIM, status, width);
                continue;
            }
            let rank = match book.rank {
                Some(r) => format!("Rank #{r}"),
                None if guest => "Your times on this PC".into(),
                None => "Unranked".into(),
            };
            self.label(left, y + 68. * s, 17. * s, ICE, &rank);
            self.align_right(
                right,
                y + 68. * s,
                16. * s,
                GOLD,
                &format!("{} trophies", book.trophies),
            );
            let mut medals = [0; 5];
            for m in book.chapters.iter().flat_map(|c| &c.levels) {
                medals[m.earned] += 1;
            }
            let n = if medals[4] > 0 { 4 } else { 3 };
            for k in 1..=n {
                let r = part([left, y + 85. * s, width, 51. * s], k - 1, n);
                self.rect(r[0], r[1], r[2], r[3], 5., WELL);
                let center = r[0] + r[2] / 2.;
                self.title(
                    [center, r[1] + 21. * s],
                    18. * s,
                    INK,
                    &medals[k].to_string(),
                    true,
                );
                self.text(
                    center,
                    r[1] + 41. * s,
                    14. * s,
                    super::story::METAL[k],
                    MEDALS[k],
                    false,
                    true,
                );
            }
            let unlocked = book.chapters.iter().filter(|c| !c.locked).count();
            let total = book.chapters.len();
            self.label(
                left,
                y + 164. * s,
                15. * s,
                INK,
                &format!("Chapters unlocked    {unlocked} / {total}"),
            );
            let area = (h - 185. * s).max(0.);
            let rows = (area / (22. * s)) as usize;
            if rows == 0 {
                continue;
            }
            let first = unlocked
                .saturating_sub(rows.saturating_sub(1))
                .min(total.saturating_sub(rows));
            let step = (area / total.max(1) as f32).clamp(22. * s, 43. * s);
            for (j, chapter) in book.chapters.iter().skip(first).take(rows).enumerate() {
                let baseline = y + 176. * s + (j + 1) as f32 * step - 5. * s;
                let done = chapter.levels.iter().filter(|m| m.finished).count();
                let (state, col) = if chapter.locked {
                    (format!("Locked: {} trophies", chapter.bar), GOLD)
                } else {
                    (format!("{done} / {}", chapter.levels.len()), MINT)
                };
                if step >= 30. * s {
                    let line = baseline + 7. * s;
                    self.rect(left, line, width, 3., 1., HOVER);
                    if !chapter.locked && done > 0 {
                        self.rect(
                            left,
                            line,
                            width * done as f32 / chapter.levels.len() as f32,
                            3.,
                            1.,
                            MINT,
                        );
                    }
                }
                self.clipped(
                    [left, baseline],
                    15. * s,
                    if chapter.locked { DIM } else { INK },
                    &chapter.title,
                    width - self.width(14. * s, &state) - 9.,
                );
                self.align_right(right, baseline, 14. * s, col, &state);
            }
        }
    }
    pub(super) fn personal_records(&mut self, b: &Browser, look: Look) {
        let a = &b.account;
        let panel = b.records_panel();
        let [x, y, w, h] = panel.frame;
        let s = panel.scale;
        let linked = a.linked.is_some();
        let left = x + 24. * s;
        let right = x + w - 24. * s;
        self.menu_panel(panel.frame, 76. * s, look);
        self.rect(
            left,
            y + 17. * s,
            42. * s,
            42. * s,
            12. * s,
            alpha(SEA, 0.1),
        );
        self.mark(Mark::Wave, [left + 21. * s, y + 38. * s], 30. * s, SEA);
        self.title(
            [left + 56. * s, y + 32. * s],
            15. * s,
            SEA,
            "WORLD OF SURF",
            false,
        );
        self.label(
            left + 56. * s,
            y + 56. * s,
            22. * s,
            INK,
            if linked {
                "My account"
            } else {
                "Steam account"
            },
        );
        let (indicator, tint) = if a.profile_problem == Some(Problem::Unlinked) {
            ("Check Steam link", GOLD)
        } else if linked {
            ("Steam linked", MINT)
        } else if a.pin.is_some() {
            ("Waiting for approval", GOLD)
        } else {
            match a.sign_in {
                SignIn::Checking => ("Checking", ICE),
                SignIn::Opening => ("Opening browser", ICE),
                SignIn::Ready => ("Not linked", ICE),
                SignIn::Expired => ("Expired", GOLD),
                SignIn::Problem(..) => ("Needs attention", GOLD),
            }
        };
        let span = self.width(14. * s, indicator) + 38. * s;
        if w > 275. * s + span {
            self.rect(
                right - span,
                y + 22. * s,
                span,
                32. * s,
                16. * s,
                alpha(tint, 0.1),
            );
            self.rect(
                right - span + 13. * s,
                y + 34. * s,
                8. * s,
                8. * s,
                4. * s,
                tint,
            );
            self.label(
                right - span + 27. * s,
                y + 43. * s,
                14. * s,
                tint,
                indicator,
            );
        }
        if linked {
            if !a.multiplayer.is_empty() {
                let available = right - span - 22. * s - (left + 253. * s);
                let width = self.width(16. * s, &a.multiplayer).min(available - 40. * s);
                if width > 0. {
                    let x = right - span - 22. * s - width;
                    if let Some(raw) = b.room_name.as_deref() {
                        self.portrait(
                            b,
                            [x - 40. * s, y + 22. * s, 32. * s, 32. * s],
                            b.display_name(raw),
                            b.room_avatar(raw),
                        );
                    }
                    self.clipped(
                        [x, y + 44. * s],
                        16. * s,
                        ICE,
                        &a.multiplayer.replace('·', "/"),
                        width,
                    );
                }
            }
            self.account_tabs(a, &panel);
            if a.tab == Tab::Records {
                self.records_table(a, &panel);
            } else {
                self.profile_table(a, &panel);
            }
        } else {
            self.steam_prompt(a, &panel);
        }
        self.rect(left, y + h - 71. * s, w - 48. * s, 1., 0., alpha(ICE, 0.14));
        let mut first = right;
        for (i, rect) in panel.controls[..TABS].iter().enumerate() {
            let Some(r @ [bx, by, bw, bh]) = *rect else {
                continue;
            };
            if i != COPY_CODE {
                first = first.min(bx);
            }
            let active = a.hover == Some(i);
            let (fill, ink) = if i == 0 || i == 2 || i == COPY_CODE || (i == 1 && !linked) {
                (if active { [0.59, 1., 0.9, 1.] } else { SEA }, style::DEEP)
            } else if active {
                (SELECTED, SEA)
            } else {
                (HOVER, INK)
            };
            self.rect(bx, by, bw, bh, 7. * s, fill);
            let caption = match i {
                0 if a.sign_in == SignIn::Expired => "Get a new code",
                0 => "Link Steam",
                1 if !linked => "Check again",
                1 => "Refresh",
                2 => "My progress",
                COPY_CODE => a.copy_caption(),
                _ if a.pin.is_some() => "Hide code",
                _ => "Back",
            };
            let px = (15. * s).min(bw * 0.8 * 15. / self.width(15., caption));
            self.text(bx + bw * 0.5, mid(r, px), px, ink, caption, false, true);
        }
        let hint = if linked {
            if a.upload {
                "Auto-send on     Tab  Switch view"
            } else {
                "Auto-send off     Tab  Switch view"
            }
        } else if a.pin.is_some() {
            "Ctrl+C  Copy code     F11  Hide or show"
        } else if a.can_link() {
            "Enter to open browser"
        } else if !a.busy() {
            "F5 to check again"
        } else {
            "Esc to go back"
        };
        if first - left > self.width(14. * s, hint) + 30. * s {
            self.mark(
                if linked { Mark::Radio } else { Mark::Left },
                [left + 8. * s, y + h - 39. * s],
                17. * s,
                if linked && a.upload { MINT } else { DIM },
            );
            self.label(left + 24. * s, y + h - 34. * s, 14. * s, DIM, hint);
        }
    }

    fn steam_prompt(&mut self, a: &Account, p: &Panel) {
        let [x, y, w, h] = p.frame;
        let s = p.scale;
        let left = x + 36. * s;
        let cy = y + 0.5 * h;
        let width = w - 72. * s;
        let center = x + w / 2.;
        if let Some(code) = &a.pin {
            self.text(
                center,
                cy - 92. * s,
                29. * s,
                INK,
                "Finish in your browser",
                false,
                true,
            );
            self.text(
                center,
                cy - 56. * s,
                17. * s,
                INK,
                "Check the Steam account on the World of Surf page.",
                false,
                true,
            );
            self.text(
                center,
                cy - 30. * s,
                17. * s,
                INK,
                "Paste this code there and select \"Link my Steam account\".",
                false,
                true,
            );
            let button = p.controls[COPY_CODE].unwrap();
            let digit = (button[0] - 18. * s - left) / 8.45;
            for (i, c) in code.chars().enumerate() {
                let cx = left + digit * (0.45 + i as f32 + if i >= 4 { 0.55 } else { 0. });
                self.rect(
                    cx - digit * 0.45,
                    cy - 6. * s,
                    digit * 0.9,
                    66. * s,
                    8. * s,
                    alpha(ICE, 0.13),
                );
                self.text(cx, cy + 43. * s, 44. * s, SEA, &c.to_string(), true, true);
            }
            self.text(
                center,
                cy + 94. * s,
                15. * s,
                GOLD,
                "Never share this code or type it in chat.",
                false,
                true,
            );
            self.text(
                center,
                cy + 124. * s,
                15. * s,
                ICE,
                "Return here after submitting. This window updates automatically.",
                false,
                true,
            );
        } else if a.can_link() {
            let retry = a.sign_in == SignIn::Expired;
            let title = if retry {
                "Your code expired"
            } else {
                "Link your Steam account"
            };
            self.clipped([left, cy - 95. * s], 30. * s, INK, title, width);
            let lead = if retry {
                "Close the old browser tab. Get a new code to try again."
            } else {
                "See your original WOS times and progress alongside your Next records."
            };
            self.clipped([left, cy - 60. * s], 16. * s, ICE, lead, width);
            for (i, text) in [
                "Sign in to Steam in the browser that opens.",
                "Enter the game's 8-digit code on the World of Surf page.",
            ]
            .iter()
            .enumerate()
            {
                let top = cy - 32. * s + i as f32 * 48. * s;
                self.rect(left, top, 32. * s, 32. * s, 10. * s, alpha(SEA, 0.12));
                self.title(
                    [left + 16. * s, top + 22. * s],
                    16. * s,
                    SEA,
                    if i == 0 { "1" } else { "2" },
                    true,
                );
                self.clipped(
                    [left + 46. * s, top + 22. * s],
                    17. * s,
                    INK,
                    text,
                    w - 120. * s,
                );
            }
            self.rect(
                left,
                cy + 77. * s,
                width,
                48. * s,
                8. * s,
                alpha(GOLD, 0.08),
            );
            self.clipped(
                [left + 14. * s, cy + 107. * s],
                15. * s,
                GOLD,
                "Choose your original Steam account. This link is permanent.",
                width - 28. * s,
            );
        } else {
            let (title, help) = match a.sign_in {
                SignIn::Problem(title, help) => (title, help),
                SignIn::Opening => (
                    "Opening Steam in your browser",
                    "Keep the game open. Your code will appear here.",
                ),
                _ => (
                    "Checking your Steam link",
                    "If you're already linked, your records will appear here.",
                ),
            };
            let tint = if a.busy() { ICE } else { GOLD };
            self.mark(
                if a.busy() { Mark::Clock } else { Mark::Radio },
                [center, cy - 64. * s],
                39. * s,
                tint,
            );
            self.text(center, cy + 2. * s, 28. * s, INK, title, false, true);
            self.text(center, cy + 43. * s, 16. * s, tint, help, false, true);
            if !a.busy() {
                self.text(
                    center,
                    cy + 93. * s,
                    15. * s,
                    DIM,
                    "You can still play without linking Steam.",
                    false,
                    true,
                );
            }
        }
    }

    fn records_table(&mut self, a: &Account, p: &Panel) {
        let [x, top, w, h] = p.list;
        let s = p.scale;
        let left = x + 12. * s;
        let right = x + w - 12. * s;
        let span = right - left;
        let compact = span < 880. * s;
        let range = a.scroll.range(a.rows.len(), p.rows);
        let counter = visible_count(range.clone(), a.rows.len());
        let y = top - 49. * s;
        self.mono([right, y], 15. * s, ICE, &counter, true);
        self.clipped(
            [left, y],
            15. * s,
            DIM,
            a.status,
            span - self.title_width(15. * s, &counter) - 16. * s,
        );
        self.rect(x, top - 34. * s, w, 32. * s, 6. * s, alpha(ICE, 0.09));
        let col_map = left + (span * 0.20).min(194. * s);
        let col_route = left + span * 0.50;
        let time_end = right - (span * 0.12).min(145. * s);
        let font = (if compact { 14. } else { 16. }) * s;
        let time_width = self.title_width(font.max(14.), "999:59.999");
        for (at, name) in [
            (left, "BOARD"),
            (col_map, "MAP"),
            (col_route, "ROUTE / STYLE"),
        ] {
            self.label(at, top - 13. * s, 13. * s, ICE, name);
        }
        for (at, name) in [(time_end, "TIME"), (right, "PLACE")] {
            self.align_right(at, top - 13. * s, 13. * s, ICE, name);
        }
        if range.is_empty() {
            let cy = top + h * 0.5;
            self.mark(Mark::Clock, [x + w * 0.5, cy - 23. * s], 36. * s, ICE);
            self.text(
                x + w * 0.5,
                cy + 24. * s,
                18. * s,
                DIM,
                if a.busy() {
                    "Loading your times..."
                } else {
                    "No records to show yet"
                },
                false,
                true,
            );
            return;
        }
        let start = self.verts.len();
        for i in range {
            let row = &a.rows[i];
            let r @ [rx, ry, rw, rh] = a.scroll.row(p.list, p.rows, i);
            if i % 2 == 0 {
                self.rect(rx, ry, rw, rh, 4. * s, alpha(ICE, 0.044));
            }
            let next = row.source == "Next";
            let source = if compact {
                row.source.strip_prefix("WOS ").unwrap_or(&row.source)
            } else {
                &row.source
            };
            let colour = if next { MINT } else { ICE };
            let tag = (self.width(14. * s, source) + 18. * s).min(col_map - left - 8. * s);
            self.rect(
                left,
                ry + rh * 0.5 - 11. * s,
                tag,
                22. * s,
                5. * s,
                alpha(colour, 0.11),
            );
            self.clipped(
                [left + 9. * s, mid(r, 14. * s)],
                14. * s,
                colour,
                source,
                tag - 16. * s,
            );
            let y = mid(r, font);
            self.clipped(
                [col_map, y],
                font,
                INK,
                &row.map,
                col_route - col_map - 10. * s,
            );
            self.clipped(
                [col_route, y],
                font,
                DIM,
                &row.route,
                time_end - col_route - time_width - 8. * s,
            );
            self.mono(
                [time_end, y],
                font,
                if next { SEA } else { INK },
                &clock(row.ms),
                true,
            );
            let rank = match row.place {
                1 => GOLD,
                2 => [0.83, 0.89, 0.96, 1.],
                3 => [0.97, 0.65, 0.47, 1.],
                _ => DIM,
            };
            let place = format!("#{}", row.place);
            let px = (right - time_end - 6. * s) / self.width(font, &place);
            self.align_right(right, y, (px * font).min(font), rank, &place);
        }
        Self::clip_rows(&mut self.verts[start..], p.list);
        if a.rows.len() > p.rows {
            self.scrollbar(p.track(), p.thumb(a), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screenshot_range_uses_only_atlas_glyphs() {
        assert_eq!(visible_count(1485..1518, 2620), "1486 - 1518 of 2620");
        assert_eq!(visible_count(0..0, 0), "0 records");
    }
    #[test]
    fn linked_tabs_share_hitboxes_and_render_at_small_and_large_sizes() {
        let mut ui = crate::ui::tick_tests::blank();
        let mut b = Browser::new(false);
        b.account.fixture_profile();
        for screen in [[720., 480.], [1280., 800.], [3840., 2160.]] {
            b.resize(screen);
            ui.resize(screen);
            for tab in Tab::ALL {
                b.account.tab = tab;
                let p = b.records_panel();
                assert_eq!(p.controls[EQUIP].is_some(), tab == Tab::Items);
                for (i, r) in p.controls.iter().enumerate() {
                    if let Some([x, y, w, h]) = *r {
                        assert_eq!(p.hit([x + w * 0.5, y + h * 0.5]), Some(i));
                        assert!(y + h <= p.list[1] || y >= p.list[1] + p.list[3]);
                    }
                }
                ui.verts.clear();
                ui.personal_records(&b, [0.94, 8., 0.]);
                assert!(!ui.verts.is_empty());
                assert!(ui.verts.iter().flatten().all(|v| v.is_finite()));
            }
        }
    }
    #[test]
    fn clipping_uses_matching_glyph_and_image_coordinates() {
        let mut verts = [0., 4.].map(|mode| {
            [
                5., 0., 40., 40., 1., 1., 1., 1., 0., 0.25, 1., 0.5, mode, 1., 0., 0.,
            ]
        });
        Ui::clip_rows(&mut verts, [0., 10., 50., 20.]);
        for q in verts {
            assert_eq!((q[1], q[3], q[9], q[11]), (10., 20., 0.375, 0.25));
        }
    }
}
