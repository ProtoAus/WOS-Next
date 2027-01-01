// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

impl Ui {
    pub(super) fn account_tabs(&mut self, a: &Account, p: &Panel) {
        let s = p.scale;
        for (tab, (caption, mark)) in Tab::ALL.into_iter().zip([
            ("Records", Mark::Clock),
            ("Profile", Mark::Rider),
            ("Items", Mark::Layers),
            ("Friends", Mark::People),
        ]) {
            let i = TABS + tab as usize;
            let r @ [x, y, w, h] = p.controls[i].unwrap();
            let (fill, ink) = if a.tab == tab {
                (SELECTED, SEA)
            } else if a.hover == Some(i) {
                (HOVER, INK)
            } else {
                (WELL, ICE)
            };
            self.rect(x, y, w, h, 7. * s, fill);
            if a.tab == tab {
                self.rect(x + 10. * s, y + h - 3. * s, w - 20. * s, 3. * s, s, SEA);
            }
            let px = 16. * s;
            let label = self.width(px, caption);
            let icon = if w > label + 44. * s { 28. * s } else { 0. };
            let left = x + (w - label - icon) * 0.5;
            if icon > 0. {
                self.mark(mark, [left + 9. * s, y + h * 0.5], 19. * s, ink);
            }
            self.label(left + icon, mid(r, px), px, ink, caption);
        }
    }

    pub(super) fn profile_table(&mut self, a: &Account, p: &Panel) {
        let [x, top, w, h] = p.list;
        let s = p.scale;
        let left = x + 12. * s;
        let right = x + w - 12. * s;
        let span = right - left;
        let y = top - 52. * s;
        let range = a.scroll.range(a.count(), p.rows);
        let mut end = right;
        if let Some(r @ [bx, by, bw, bh]) = p.controls[EQUIP] {
            let (fill, ink) = if !a.can_equip() {
                (WELL, DIM)
            } else if a.hover == Some(EQUIP) {
                ([0.59, 1., 0.9, 1.], style::DEEP)
            } else {
                (SEA, style::DEEP)
            };
            self.rect(bx, by, bw, bh, 7. * s, fill);
            self.text(
                bx + bw * 0.5,
                mid(r, 15. * s),
                15. * s,
                ink,
                a.equip_caption(),
                false,
                true,
            );
            end = bx - 15. * s;
        }
        if !range.is_empty() {
            let counter = visible_count(range.clone(), a.count());
            self.mono([end, y], 15. * s, ICE, &counter, true);
            end -= self.title_width(15. * s, &counter) + 16. * s;
        }
        let Some(profile) = a.profile() else {
            let (message, hint) = match a.profile_problem {
                None if a.loading_profile() => (
                    "Loading your WOS profile...",
                    "You can browse records while you wait.",
                ),
                None => ("Profile not synced", "Press F5 to refresh your account."),
                Some(Problem::Conflict) => (
                    "Equipment change not confirmed",
                    "Press F5 to check your equipment before trying again.",
                ),
                Some(Problem::Unlinked) => (
                    "Steam link not confirmed",
                    "Press F5 to check your link again.",
                ),
                Some(Problem::Unavailable) => (
                    "Profile unavailable",
                    "Check that your account helper is up to date, then press F5.",
                ),
                Some(Problem::Failed) => (
                    "Could not confirm profile data",
                    "Press F5 to check your profile and equipment again.",
                ),
            };
            let cy = top + h * 0.5;
            let tint = if a.profile_problem.is_some() {
                GOLD
            } else {
                ICE
            };
            self.mark(Mark::Radio, [x + w * 0.5, cy - 48. * s], 38. * s, tint);
            self.text(x + w * 0.5, cy, 21. * s, INK, message, false, true);
            self.text(x + w * 0.5, cy + 34. * s, 16. * s, tint, hint, false, true);
            return;
        };
        let (status, colour) = match a.tab {
            Tab::Profile => (
                format!("Original WOS  /  {}", a.synced_profile().unwrap()),
                ICE,
            ),
            Tab::Items if a.changing() => ("Waiting for server confirmation...".into(), ICE),
            Tab::Items if a.saved => ("Equipment updated on WOS".into(), MINT),
            Tab::Items if profile.revision < 0 => ("Read-only inventory".into(), GOLD),
            Tab::Items if let Some(i) = a.selected_item => {
                let item = &profile.items[i];
                let action = if a.can_equip() {
                    "Enter to confirm"
                } else if a.busy() {
                    "Loading records"
                } else {
                    "Read only"
                };
                (format!("{action}  /  {}", item.name), ICE)
            }
            Tab::Items => ("Select an item with a click or Up / Down".into(), DIM),
            Tab::Friends => {
                let availability = |ok| if ok { "synced" } else { "unavailable" };
                (
                    format!(
                        "WOS: {}     Steam: {}",
                        availability(profile.wos),
                        availability(profile.steam)
                    ),
                    if profile.wos && profile.steam {
                        ICE
                    } else {
                        GOLD
                    },
                )
            }
            Tab::Records => return,
        };
        self.clipped([left, y], 15. * s, colour, &status, end - left);
        let wide = span >= 860. * s;
        let (cols, titles) = match a.tab {
            Tab::Profile => ([0., 0.36, 1., 1., 1.], ["STATISTIC", "VALUE", "", "", ""]),
            Tab::Items => (
                [0., 0.44, 0.61, 0.81, 1.],
                ["ITEM", "COLOUR", "STATE", "ACCESS", ""],
            ),
            Tab::Friends if wide => (
                [0., 0.14, 0.43, 0.64, 0.84],
                ["SOURCE", "PLAYER", "PROFILE", "RELATION", "STATUS"],
            ),
            Tab::Friends => (
                [0., 0.16, 0.60, 0.80, 1.],
                ["SOURCE", "PLAYER", "RELATION", "STATUS", ""],
            ),
            Tab::Records => return,
        };
        let cols = cols.map(|fraction| left + span * fraction);
        self.rect(x, top - 34. * s, w, 32. * s, 6. * s, alpha(ICE, 0.09));
        for (at, title) in cols.into_iter().zip(titles) {
            self.label(at, top - 13. * s, 13. * s, ICE, title);
        }
        if range.is_empty() {
            let message = match a.tab {
                Tab::Profile => "No WOS statistics to show yet",
                Tab::Items if profile.revision < 0 => "Inventory unavailable",
                Tab::Items => "No items to show yet",
                Tab::Friends if !profile.wos && !profile.steam => {
                    "Friends unavailable. Press F5 to retry."
                }
                _ => "No friends or requests to show yet",
            };
            self.text(
                x + w * 0.5,
                top + h * 0.5,
                18. * s,
                DIM,
                message,
                false,
                true,
            );
            return;
        }
        let start = self.verts.len();
        let font = if wide { 16. } else { 15. } * s;
        for i in range {
            let r @ [rx, ry, rw, rh] = a.scroll.row(p.list, p.rows, i);
            if a.tab == Tab::Items && a.selected_item == Some(i) {
                self.rect(rx, ry, rw, rh, 4. * s, SELECTED);
                self.rect(rx, ry + 4. * s, 4. * s, rh - 8. * s, s, SEA);
            } else if i % 2 == 0 {
                self.rect(rx, ry, rw, rh, 4. * s, alpha(ICE, 0.044));
            }
            let mut cell = |column: usize, text: &str, ink| {
                let width = cols.get(column + 1).copied().unwrap_or(right) - cols[column] - 8. * s;
                // The atlas has one ASCII fallback, not one glyph per UTF-8 byte.
                let ascii;
                let text = if text.is_ascii() {
                    text
                } else {
                    ascii = text.replace(|c: char| !c.is_ascii(), "?");
                    &ascii
                };
                if self.width(font, text) <= width {
                    self.label(cols[column], mid(r, font), font, ink, text);
                    return;
                }
                let small = (font * 0.87).max(12.);
                let mut split = text.len() / 2;
                if let Some(space) = text[..split].rfind(' ')
                    && self.width(small, &text[space + 1..]) <= width
                {
                    split = space;
                }
                for (line, offset) in [(&text[..split], -0.58), (text[split..].trim_start(), 0.58)]
                {
                    self.clipped(
                        [cols[column], mid(r, small) + offset * small],
                        small,
                        ink,
                        line,
                        width,
                    );
                }
            };
            match a.tab {
                Tab::Profile => {
                    let (label, value) = &profile.stats[i];
                    cell(0, label, ICE);
                    cell(1, value, INK);
                }
                Tab::Items => {
                    let item = &profile.items[i];
                    cell(0, &item.name, INK);
                    cell(1, &item.colour.to_string(), ICE);
                    if item.on {
                        cell(2, "Equipped", MINT);
                    } else {
                        cell(2, "Off", DIM);
                    }
                    if item.can_change {
                        cell(3, "Editable", ICE);
                    } else {
                        cell(3, "Read only", DIM);
                    }
                }
                Tab::Friends => {
                    let friend = &profile.friends[i];
                    if friend.steam {
                        cell(0, "Steam", ICE);
                    } else {
                        cell(0, "WOS", MINT);
                    }
                    cell(1, &friend.name, INK);
                    if wide {
                        cell(2, &friend.handle, DIM);
                    }
                    let relation = if wide { 3 } else { 2 };
                    let (text, ink) = match friend.relation {
                        Relation::Outgoing => ("Sent", ICE),
                        Relation::Incoming => ("Incoming", GOLD),
                        Relation::Accepted => ("Accepted", MINT),
                        Relation::Blocked => ("Blocked", DIM),
                    };
                    cell(relation, text, ink);
                    if friend.online {
                        cell(relation + 1, "Online", MINT);
                    } else {
                        cell(relation + 1, "Offline", DIM);
                    }
                }
                Tab::Records => unreachable!(),
            }
        }
        Self::clip_rows(&mut self.verts[start..], p.list);
        if a.count() > p.rows {
            self.scrollbar(p.track(), p.thumb(a), false);
        }
    }
}
