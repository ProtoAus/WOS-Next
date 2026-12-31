// SPDX-License-Identifier: GPL-2.0-or-later
//! Only the visible rows enter the existing glyph batch. The parent retains
//! that batch until the selection, capture prompt or visible list changes.
use super::{
    DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    window::{BODY, HOVER, ITEM, Look, MINT, SELECTED, SMALL},
};
use crate::console::{bindings::*, window::TEXT};

pub(super) fn legend(key: &str) -> String {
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
    pub(super) fn key_bindings(&mut self, b: &Bindings, hover: u8, look: Look) {
        let l = b.layout;
        let note = if b.changed { "Unsaved changes" } else { "" };
        self.window(l.panel, "Key bindings", (note, GOLD), hover, look);
        if b.mode == Mode::Browse {
            self.button(
                l.extra,
                "Restore defaults",
                if b.hover == Hit::Defaults {
                    HOVER
                } else {
                    WELL
                },
                INK,
            );
        }
        let [left, top, width, _] = l.list;
        let name = left + TEXT;
        self.label(name, top - 9., SMALL, DIM, "Action");
        for (i, label) in ["Primary", "Alternate 1", "Alternate 2"]
            .into_iter()
            .enumerate()
        {
            let x = l.col[i] + l.width / 2.;
            self.text(x, top - 9., SMALL, DIM, label, false, true);
        }
        let editing = b.mode == Mode::Capture;
        for (idx, &(label, cmd)) in ROWS.iter().enumerate().skip(b.first).take(l.rows) {
            let a = (top + (idx - b.first) as f32 * l.row).round();
            let end = (top + (idx + 1 - b.first) as f32 * l.row).round();
            let mid = ((a + end) * 0.5).round();
            if cmd.is_empty() {
                self.label(name, mid + 6., SMALL, MINT, label);
                let start = name + self.width(SMALL, label) + TEXT;
                let line = left + width - TEXT - start;
                self.rect(start, mid, line, 1., 0., alpha(MINT, 0.19));
                continue;
            }
            self.row(
                [left, a + 1., width, end - a - 2.],
                b.row == idx,
                matches!(b.hover, Hit::Row(i) | Hit::Key(i, _) if i == idx),
            );
            self.clipped([name, mid + 6.], BODY, INK, label, l.col[0] - name - 8.);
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
                self.rect(left, a + 3., l.width, end - a - 6., ITEM, bg);
                let size = if self.width(SMALL, &label) > l.width - 12. {
                    13.
                } else {
                    SMALL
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
        let (tip, colour) = if !b.note.is_empty() {
            (b.note.as_str(), GOLD)
        } else if editing {
            ("Press a key, mouse button or wheel. Esc cancels.", GOLD)
        } else {
            (
                "Enter changes a key   Del clears it   Ctrl+Enter applies",
                DIM,
            )
        };
        self.footer(l.panel, l.cancel[0], colour, tip);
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
