// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Steam approval and the personal-records ledger. Only the visible
//! slice is drawn; the same panel and scroll geometry drive pointer input.
use super::*;
use crate::console::browser::account::{Account, Panel};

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
        let [x, y, w, _] = l.left;
        let player = p.books.iter().find(|book| !book.player.is_empty());
        let label = if !b.story.wos {
            "Offline practice"
        } else if p.profile.is_empty() {
            "No WOS profile selected"
        } else {
            "WOS profile"
        };
        let mut title_x = x + 14. * s;
        if let Some(book) = player {
            self.portrait(
                b,
                [title_x, y + 10. * s, 46. * s, 46. * s],
                &book.player,
                p.avatar(),
            );
            title_x += 58. * s;
        }
        self.title([title_x, y + 29. * s], 21. * s, INK, "Account", false);
        self.clipped(
            [title_x, y + 53. * s],
            15. * s,
            ICE,
            player.map_or(label, |a| &a.player),
            x + w - title_x - 12. * s,
        );
        if b.account.enabled {
            self.button(b.records_button(), "Steam & records   F11", SELECTED, INK);
        }
        for i in 0..2 {
            let rect = b.progress_panel(i);
            let [x, y, w, h] = rect;
            let left = x + 16. * s;
            let width = w - 32. * s;
            let right = left + width;
            let book = b.story.ladder(i);
            let hover = b.hover == Hit::Page(STORY + i);
            self.menu_panel(rect, 48. * s, look);
            self.rect(x, y, w, 3., 1., if hover { MINT } else { ICE });
            self.title([left, y + 34. * s], 20. * s, INK, PAGES[STORY + i], false);
            self.align_right(right, y + 34. * s, 16. * s, MINT, "View  >");
            if b.story.wos && (book.player.is_empty() || book.chapters.is_empty()) {
                let status = if p.profile.is_empty() {
                    "Open this ladder and choose View profile"
                } else if p.status[i].is_empty() {
                    "Reading WOS..."
                } else {
                    &p.status[i]
                };
                self.clipped([left, y + 78. * s], 15. * s, DIM, status, width);
                continue;
            }
            let rank = book.rank.map_or_else(
                || if b.story.wos { "Unranked" } else { "Local" }.to_owned(),
                |r| format!("Rank #{r}"),
            );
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
        let panel = a.panel(b.layout.screen);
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
                "Personal records"
            } else {
                "Steam account"
            },
        );
        let indicator = if linked {
            "Steam linked"
        } else if a.busy() {
            "Connecting"
        } else {
            "Not linked"
        };
        let tint = if linked { MINT } else { ICE };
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
            self.records_table(a, &panel);
        } else {
            self.steam_prompt(a, &panel);
        }
        self.rect(left, y + h - 71. * s, w - 48. * s, 1., 0., alpha(ICE, 0.14));
        let mut first = right;
        for (i, rect) in panel.controls.iter().enumerate() {
            let Some(r @ [bx, by, bw, bh]) = *rect else {
                continue;
            };
            first = first.min(bx);
            let enabled = i == 3 || !a.busy();
            let active = a.hover == Some(i) && enabled;
            let (fill, ink) = if i == 0 {
                (if active { [0.59, 1., 0.9, 1.] } else { SEA }, style::DEEP)
            } else if !enabled {
                (WELL, alpha(DIM, 0.6))
            } else if active {
                (SELECTED, SEA)
            } else {
                (HOVER, INK)
            };
            self.rect(bx, by, bw, bh, 7. * s, fill);
            let caption = ["Link Steam", "Refresh", "", "Back"][i];
            let px = (15. * s).min(bw * 0.8 * 15. / self.width(15., caption));
            self.text(bx + bw * 0.5, mid(r, px), px, ink, caption, false, true);
        }
        let hint = if linked {
            if a.upload {
                "Auto-send on"
            } else {
                "Auto-send off"
            }
        } else if a.can_link() {
            "Enter to link"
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
        let headline = if a.pin.is_some() {
            "Your sign-in code"
        } else if a.can_link() {
            "Bring your records with you"
        } else if a.busy() {
            "Connecting to Steam"
        } else {
            "Sign-in incomplete"
        };
        let cy = y + 0.5 * h;
        self.clipped([left, cy - 76. * s], 32. * s, INK, headline, w - 72. * s);
        if let Some(code) = &a.pin {
            self.clipped(
                [left, cy - 43. * s],
                16. * s,
                DIM,
                "Enter these eight digits on the World of Surf page in your browser.",
                w - 72. * s,
            );
            let digit = ((w - 72. * s) / 8.6).min(56. * s);
            for (i, c) in code.chars().enumerate() {
                let cx = left + digit * (0.45 + i as f32 + if i >= 4 { 0.55 } else { 0. });
                self.rect(
                    cx - digit * 0.45,
                    cy - 15. * s,
                    digit * 0.9,
                    66. * s,
                    8. * s,
                    alpha(ICE, 0.13),
                );
                self.text(cx, cy + 34. * s, 44. * s, SEA, &c.to_string(), true, true);
            }
            self.clipped(
                [left, cy + 89. * s],
                15. * s,
                GOLD,
                "Keep this code private. Never share it with another player.",
                w - 72. * s,
            );
        } else if a.can_link() {
            for (i, text) in [
                "Sign in through Steam in your browser.",
                "Confirm the code shown here to link your records.",
            ]
            .iter()
            .enumerate()
            {
                let top = cy - 42. * s + i as f32 * 50. * s;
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
            self.clipped([left, cy + 92. * s], 15. * s, GOLD, a.status, w - 72. * s);
        } else {
            self.clipped(
                [left, cy - 20. * s],
                16. * s,
                if a.busy() { ICE } else { GOLD },
                a.status,
                w - 72. * s,
            );
            if !a.busy() {
                self.label(
                    left,
                    cy + 30. * s,
                    15. * s,
                    DIM,
                    "Use Refresh to check your invitation again.",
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
