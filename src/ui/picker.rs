// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    window::{HOVER, MINT, SELECTED},
};
use crate::console::picker::*;

impl Ui {
    // Rebuild only on a selection, filter, window or hover change. No timers,
    // disk accesses or new texture bindings; emit only visible rows.
    pub(super) fn map_picker(&mut self, p: &Picker, hover: u8) {
        let n = p.matches.len();
        let l = p.layout;
        let [x, y, w, h] = l.panel;
        self.window(l.panel, "Local maps", hover, 0.985, 15., false);
        self.button(
            l.bindings,
            "Key bindings    F2",
            if p.hover == Hit::Bindings {
                SELECTED
            } else {
                WELL
            },
            ICE,
        );
        let [sx, sy, sw, sh] = l.search;
        self.rect(sx - 1., sy - 1., sw + 2., sh + 2., 10., alpha(ICE, 0.42));
        self.rect(sx, sy, sw, sh, 9., [0.057, 0.069, 0.098, 1.]);
        self.label(sx + 17., sy + 34., 20., ICE, ">");
        let range = super::text::input_range(&p.query, p.query.len(), 20., sw - 106.);
        let query = &p.query[range];
        if query.is_empty() {
            self.label(sx + 54., sy + 34., 20., DIM, "Type to search maps");
        } else {
            self.label(sx + 46., sy + 34., 20., INK, query);
            self.button(
                l.clear,
                "X",
                if p.hover == Hit::Clear {
                    HOVER
                } else {
                    super::PANEL
                },
                DIM,
            );
        }
        self.rect(
            sx + 46. + self.width(20., query),
            sy + 16.,
            2.,
            22.,
            1.,
            ICE,
        );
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
        let count = if n == 0 {
            "0 maps".into()
        } else {
            format!("{}-{} of {n}", p.first + 1, end)
        };
        self.align_right(sx + sw, y + 161., 17., DIM, &count);
        let [left, top, width, height] = l.list;
        if n == 0 {
            let missing = p.entries.is_empty();
            let mid = top + height * 0.5;
            self.title(
                [x + w / 2., mid - 5.],
                24.,
                INK,
                if missing {
                    "No local maps available"
                } else {
                    "No maps match"
                },
                true,
            );
            self.text(
                x + w / 2.,
                mid + 28.,
                18.,
                DIM,
                if missing {
                    "Put .bsp files in maps/ next to wosnext, then press F5."
                } else {
                    "Clear the search or change the filter."
                },
                false,
                true,
            );
        }
        for i in p.first..end {
            let map = p.entry(i).unwrap();
            let a = (top + (i - p.first) as f32 * l.row).round();
            let b = (top + (i + 1 - p.first) as f32 * l.row).round();
            let mid = ((a + b) * 0.5).round();
            let chosen = i == p.selected;
            if chosen || p.hover == Hit::Row(i) {
                self.rect(
                    left,
                    a + 1.,
                    width,
                    b - a - 2.,
                    7.,
                    if chosen { SELECTED } else { HOVER },
                );
                if chosen {
                    self.rect(left, a + 8., 3., b - a - 16., 1.5, ICE);
                }
            }
            let right = left + width;
            let name = &map.name;
            let room = width - 238.;
            if self.width(19., name) > room {
                // Map identifiers are ASCII; keep both ends distinguishable.
                let tail = format!("...{}", &name[name.len().saturating_sub(11)..]);
                let max = room - self.width(19., &tail);
                let head = super::text::input_range(name, 0, 19., max);
                self.label(
                    left + 18.,
                    mid + 7.,
                    19.,
                    INK,
                    &format!("{}{tail}", &name[head]),
                );
            } else {
                self.label(left + 18., mid + 7., 19., INK, name);
            }
            if map.current {
                self.align_right(right - 140., mid + 6., 15., GOLD, "Current");
            }
            let (kind, col) = if p.preview {
                ("Preview", DIM)
            } else if map.native {
                ("Course", ICE)
            } else {
                ("Free play", MINT)
            };
            self.rect(right - 104., mid - 3., 7., 7., 3.5, col);
            self.label(right - 88., mid + 6., 16., col, kind);
        }
        if n > l.rows {
            self.scrollbar(l.track, p.thumb(), p.hover == Hit::Scroll);
        }
        self.footer(l.panel);
        let selected = p.entry(p.selected);
        let mut action = "Open map";
        if let Some(error) = &p.error {
            self.clipped([sx, y + h - 98.], 16., GOLD, error, sw);
        } else if let Some(map) = selected {
            if map.current {
                action = "Resume";
            } else if p.preview {
                action = "Preview";
            }
            let help = if self.width(19., &map.name) > width - 238. {
                &map.name
            } else if map.current {
                "You're on this map."
            } else if p.preview {
                "Free flight only. No player collision."
            } else if map.native {
                "Practice with course timing on supported map versions."
            } else {
                "Untimed free play.   R restart    V noclip"
            };
            self.clipped([sx, y + h - 98.], 17., INK, help, sw);
        }
        self.clipped(
            [sx, y + h - 44.],
            16.,
            DIM,
            if p.launch {
                "Arrows select    Enter open    F5 refresh    Esc quit"
            } else {
                "Arrows select    Enter open    F5 refresh    Esc back"
            },
            sw - 208.,
        );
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
