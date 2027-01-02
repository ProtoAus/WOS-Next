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
    fn look_slider(&mut self, b: &Bindings, i: usize) {
        let s = &SETTINGS[i];
        let slider = b.slider(i);
        let active = b.focus == Some(i);
        let hot = b.hover == Hit::Slider(i) || b.hover == Hit::Number(i);
        let [left, top, _, height] = slider.row;
        let mid = (top + height * 0.5).round();
        self.row(slider.row, active, hot);
        self.label(left + TEXT, mid - 2., 18., INK, s.label);
        self.label(left + TEXT, mid + 17., 14., DIM, s.unit);
        let (x, w) = slider.span();
        let editor = match &b.mode {
            Mode::Number(edit) if active => Some(edit),
            _ => None,
        };
        let value = editor.and_then(|edit| edit.value(s)).unwrap_or(b.values[i]);
        let fill = s.fraction(value) * w;
        let tint = if active || hot { MINT } else { ICE };
        self.rect(x, mid - 5., w, 10., 5., WELL);
        self.rect(x, mid - 5., fill, 10., 5., tint);
        let r = Slider::RADIUS;
        self.rect(x + fill - r, mid - r, 2. * r, 2. * r, r, tint);
        self.rect(x + fill - 4., mid - 4., 8., 8., 4., WELL);

        let [x, y, w, h] = slider.number;
        if let Some(edit) = editor {
            self.rect(x, y, w, h, ITEM, GOLD);
            let at = edit.cursor.unwrap_or(edit.text.len());
            let range = super::text::input_range(&edit.text, at, 18., w - 16.);
            let text = &edit.text[range.clone()];
            let start = x + (w - self.width(18., text)) * 0.5;
            if edit.cursor.is_some() {
                self.rect(x + 2., y + 2., w - 4., h - 4., ITEM, WELL);
                let caret = start + self.width(18., &edit.text[range.start..at]);
                self.rect(caret, mid - 11., 2., 22., 1., GOLD);
                self.label(start, mid + 6., 18., INK, text);
            } else {
                self.label(start, mid + 6., 18., WELL, text);
            }
        } else {
            let mut text = value.to_string();
            if self.width(14., &text) > w - 12. {
                text = format!("{value:e}");
            }
            let size = if self.width(18., &text) <= w - 12. {
                18.
            } else {
                14.
            };
            let (bg, fg) = if b.hover == Hit::Number(i) {
                (tint, WELL)
            } else {
                (WELL, tint)
            };
            self.rect(x, y, w, h, ITEM, bg);
            self.text(x + w * 0.5, mid + 6., size, fg, &text, false, true);
        }
    }
    pub(super) fn key_bindings(&mut self, b: &Bindings, hover: u8, look: Look) {
        if b.page.open {
            return self.pad_page(b, hover, look);
        }
        let l = b.keys();
        let tabs = b.page.style.is_some();
        let note = if b.changed() && !tabs {
            "Unsaved changes"
        } else {
            ""
        };
        self.window(l.panel, "Key bindings", (note, GOLD), hover, look);
        if tabs {
            self.pad_tabs(b);
        }
        if matches!(b.mode, Mode::Browse | Mode::Number(_)) {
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
        if b.tuning {
            for i in 0..SETTINGS.len() {
                self.look_slider(b, i);
            }
        }
        if !b.tuning && b.first == 0 {
            let hint = if b.hint()[2] > 260. {
                "^  Scroll up for sensitivity & turn speed"
            } else {
                "^  Scroll up for look settings"
            };
            self.label(
                name,
                top - 9.,
                14.,
                if b.hover == Hit::Hint { INK } else { ICE },
                hint,
            );
        } else {
            self.label(name, top - 9., SMALL, DIM, "Action");
        }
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
                b.focus.is_none() && b.row == idx,
                matches!(b.hover, Hit::Row(i) | Hit::Key(i, _) if i == idx),
            );
            self.clipped([name, mid + 6.], BODY, INK, label, l.col[0] - name - 8.);
            for (j, left) in l.col.into_iter().enumerate() {
                let selected = b.focus.is_none() && (b.row, b.col) == (idx, j);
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
        self.scrollbar(l.track, b.thumb(), b.hover == Hit::Scroll);
        let range;
        let (tip, colour) = if !b.note.is_empty() {
            (b.note.as_str(), GOLD)
        } else if editing {
            ("Press a key, mouse button or wheel. Esc cancels.", GOLD)
        } else if let (Mode::Number(_), Some(i)) = (&b.mode, b.focus) {
            let s = &SETTINGS[i];
            range = format!("{} to {}   Enter confirms   Esc cancels", s.min, s.max);
            (range.as_str(), GOLD)
        } else if b.tuning {
            ("Drag a slider or click its number to type a value.", DIM)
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
