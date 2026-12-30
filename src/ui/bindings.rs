// SPDX-License-Identifier: GPL-2.0-or-later
//! Only the visible rows enter the existing glyph batch. The parent retains
//! that batch until the selection, capture prompt or visible list changes.
use super::{
    DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    window::{HOVER, MINT, SELECTED},
};
use crate::console::bindings::*;

fn legend(key: &str) -> String {
    match key {
        "mwheelup" => "Wheel up".into(),
        "mwheeldown" => "Wheel down".into(),
        "return" => "Enter".into(),
        "backslash" => "\\".into(),
        "semicolon" => ";".into(),
        "apostrophe" => "'".into(),
        "leftbracket" => "[".into(),
        "rightbracket" => "]".into(),
        _ if let Some(n) = key.strip_prefix("mouse") => format!("Mouse {n}"),
        _ if key.len() > 13 => format!(
            "{}..",
            key[..key.floor_char_boundary(11)].to_ascii_uppercase()
        ),
        _ => key.to_ascii_uppercase(),
    }
}
impl Ui {
    pub(super) fn key_bindings(&mut self, b: &Bindings, hover: u8) {
        let l = b.layout;
        let [x, y, w, h] = l.panel;
        self.window(l.panel, "Key bindings", hover, 0.985, 15., false);
        if b.changed {
            self.align_right(x + w - 68., y + 29., 16., GOLD, "Unsaved changes");
        }
        let [left, top, width, _] = l.list;
        let name = left + 18.;
        self.title([name, top - 14.], 16., DIM, "Action", false);
        for (i, label) in ["Primary", "Alternate 1", "Alternate 2"]
            .into_iter()
            .enumerate()
        {
            self.title([l.col[i] + l.width / 2., top - 14.], 16., DIM, label, true);
        }
        let editing = b.mode == Mode::Capture;
        for (idx, &(label, cmd)) in ROWS.iter().enumerate().skip(b.first).take(l.rows) {
            let a = (top + (idx - b.first) as f32 * l.row).round();
            let end = (top + (idx + 1 - b.first) as f32 * l.row).round();
            let mid = ((a + end) * 0.5).round();
            if cmd.is_empty() {
                self.label(name, mid + 6., 16., MINT, label);
                let start = name + self.width(16., label) + 18.;
                self.rect(
                    start,
                    mid,
                    left + width - start - 12.,
                    1.,
                    0.,
                    alpha(MINT, 0.19),
                );
                continue;
            }
            let hovered = matches!(b.hover,Hit::Row(i)|Hit::Key(i,_) if i==idx);
            if b.row == idx || hovered {
                self.rect(
                    left,
                    a + 1.,
                    width,
                    end - a - 2.,
                    7.,
                    if b.row == idx { SELECTED } else { HOVER },
                );
                if b.row == idx {
                    self.rect(left, a + 9., 3., end - a - 18., 1.5, ICE);
                }
            }
            self.clipped([name, mid + 6.], 18., INK, label, l.col[0] - name - 8.);
            for (j, left) in l.col.into_iter().enumerate() {
                let selected = (b.row, b.col) == (idx, j);
                let key = b.slots[idx][j].as_deref();
                let label = if editing && selected {
                    "Press key".into()
                } else {
                    key.map_or_else(|| "-".into(), legend)
                };
                let (bg, fg) = if selected && editing {
                    (GOLD, WELL)
                } else if selected {
                    (ICE, WELL)
                } else if b.hover == Hit::Key(idx, j) {
                    (SELECTED, ICE)
                } else if key.is_some() {
                    (WELL, INK)
                } else {
                    (alpha(WELL, 0.46), alpha(DIM, 0.65))
                };
                self.rect(left, a + 5., l.width, end - a - 10., 6., bg);
                let size = if self.width(17., &label) > l.width - 12. {
                    14.
                } else {
                    17.
                };
                let text = super::text::input_range(&label, 0, size, l.width - 10.);
                self.text(
                    left + l.width * 0.5,
                    mid + 6.,
                    size,
                    fg,
                    &label[..label.floor_char_boundary(text.end)],
                    false,
                    true,
                );
            }
        }
        if l.rows < ROWS.len() {
            self.scrollbar(l.track, b.thumb(), b.hover == Hit::Scroll);
        }
        self.footer(l.panel);
        let (tip, colour) = if !b.note.is_empty() {
            (b.note.as_str(), GOLD)
        } else if editing {
            (
                "Press a key, mouse button or wheel direction. Esc cancels.",
                GOLD,
            )
        } else {
            (
                "Click a key or press Enter to change.   Del clears.   Ctrl+Enter applies.",
                DIM,
            )
        };
        self.clipped([left, y + h - 98.], 17., colour, tip, w - 52.);
        if b.mode == Mode::Browse {
            self.button(
                l.defaults,
                "Restore defaults",
                if b.hover == Hit::Defaults {
                    HOVER
                } else {
                    WELL
                },
                INK,
            );
        }
        self.button(
            l.cancel,
            "Cancel",
            if b.hover == Hit::Cancel { HOVER } else { WELL },
            INK,
        );
        if !editing {
            let text = match b.mode {
                Mode::Conflict(_) => "Move key",
                Mode::Defaults => "Restore",
                _ => "Apply",
            };
            self.button(
                l.apply,
                text,
                if b.hover == Hit::Apply { INK } else { ICE },
                WELL,
            );
        }
    }
}
