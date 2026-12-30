// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    DIM, GOLD, ICE, INK, Ui, WELL,
    window::{BODY, HOVER, Look, MINT, SELECTED, SMALL},
};
use crate::console::{picker::*, window::TEXT};

impl Ui {
    // Rebuild only on a selection, filter, window or hover change. No timers,
    // disk accesses or new texture bindings; emit only visible rows.
    pub(super) fn map_picker(&mut self, p: &Picker, hover: u8, look: Look) {
        let n = p.matches.len();
        let l = p.layout;
        self.window(l.panel, "Maps", (&n.to_string(), DIM), hover, look);
        self.button(
            l.extra,
            "Key bindings   F2",
            if p.hover == Hit::Bindings {
                HOVER
            } else {
                WELL
            },
            INK,
        );
        self.button(
            l.hud,
            "Edit HUD   F3",
            if p.hover == Hit::Hud { HOVER } else { WELL },
            INK,
        );
        let [sx, sy, sw, sh] = l.search;
        let base = sy + sh / 2. + 6.;
        self.well(l.search, base, BODY);
        let left = sx + TEXT + 18.;
        let range = super::text::input_range(&p.query, p.query.len(), BODY, sw - 66.);
        let query = &p.query[range];
        if query.is_empty() {
            self.label(left + 7., base, BODY, DIM, "Search");
        } else {
            self.label(left, base, BODY, INK, query);
            self.button(
                l.clear,
                "X",
                if p.hover == Hit::Clear { HOVER } else { WELL },
                DIM,
            );
        }
        let caret = left + self.width(BODY, query);
        self.rect(caret, sy + 7., 2., sh - 14., 1., ICE);
        for (i, name) in TABS.iter().enumerate() {
            let (bg, fg) = if i == p.filter {
                (SELECTED, ICE)
            } else if p.hover == Hit::Tab(i) {
                (HOVER, INK)
            } else {
                (WELL, DIM)
            };
            self.button(l.tab(i), name, bg, fg);
        }
        let end = (p.first + l.rows).min(n);
        let [left, top, width, height] = l.list;
        if n == 0 {
            let (title, help) = if p.entries.is_empty() {
                (
                    "No maps yet",
                    "Put .bsp files in maps/ next to wosnext, then press F5.",
                )
            } else {
                ("No maps match", "Clear the search or change the filter.")
            };
            let x = left + width / 2.;
            let mid = top + height * 0.5;
            self.text(x, mid - 6., 19., INK, title, false, true);
            self.text(x, mid + 18., BODY, DIM, help, false, true);
        }
        let right = left + width;
        let room = width - 190.;
        for i in p.first..end {
            let map = p.entry(i).unwrap();
            let a = (top + (i - p.first) as f32 * l.row).round();
            let b = (top + (i + 1 - p.first) as f32 * l.row).round();
            let mid = ((a + b) * 0.5).round();
            self.row(
                [left, a + 1., width, b - a - 2.],
                i == p.selected,
                p.hover == Hit::Row(i),
            );
            let name = &map.name;
            let base = mid + 6.;
            if self.width(BODY, name) > room {
                // Map identifiers are ASCII; keep both ends distinguishable.
                let tail = format!("...{}", &name[name.len().saturating_sub(11)..]);
                let max = room - self.width(BODY, &tail);
                let head = super::text::input_range(name, 0, BODY, max);
                let short = format!("{}{tail}", &name[head]);
                self.label(left + TEXT, base, BODY, INK, &short);
            } else {
                self.label(left + TEXT, base, BODY, INK, name);
            }
            if map.current {
                self.align_right(right - 98., base, SMALL, GOLD, "Current");
            }
            let (kind, col) = if p.preview {
                ("Preview", DIM)
            } else if map.native {
                ("Course", ICE)
            } else {
                ("Free play", MINT)
            };
            self.rect(right - 86., mid - 3., 7., 7., 3.5, col);
            self.label(right - 72., base, SMALL, col, kind);
        }
        if n > l.rows {
            self.scrollbar(l.track, p.thumb(), p.hover == Hit::Scroll);
        }
        let selected = p.entry(p.selected);
        let (tip, colour) = if let Some(error) = &p.error {
            (error.as_str(), GOLD)
        } else if let Some(map) = selected.filter(|m| self.width(BODY, &m.name) > room) {
            (map.name.as_str(), INK)
        } else if p.launch {
            ("Enter opens   F5 refreshes   Esc quits", DIM)
        } else {
            ("Enter opens   F5 refreshes   Esc closes", DIM)
        };
        self.footer(l.panel, l.apply[0], colour, tip);
        let action = match selected {
            Some(map) if map.current => "Resume",
            Some(_) if p.preview => "Preview",
            _ => "Open",
        };
        let (bg, fg) = if selected.is_none() {
            (WELL, DIM)
        } else if p.hover == Hit::Load {
            (INK, WELL)
        } else {
            (ICE, WELL)
        };
        self.button(l.apply, action, bg, fg);
    }
}
