// SPDX-License-Identifier: GPL-2.0-or-later
use super::{DIM, ICE, INK, Ui, WELL, window::MINT};
use crate::photos::{
    Entry,
    sheet::{Hit, Layout, Sheet},
};

impl Ui {
    pub(crate) fn photo_sheet(&mut self, entries: &[Entry], sheet: &Sheet, l: &Layout) {
        self.verts.clear();
        let [w, h] = self.screen;
        let [x, y, pw, ph] = l.panel;
        let bg = [0.038, 0.067, 0.111, 1.];
        let pane = [0.065, 0.107, 0.17, 1.];
        let hover = [0.125, 0.207, 0.30, 1.];
        let green = [0.32, 0.95, 0.68, 1.];
        self.rect(0., 0., w, h, 0., bg);
        self.rect(x, y, pw, ph, 18., pane);
        self.title(
            [x + 22., y + 39.],
            24.,
            INK,
            if sheet.drafts {
                "Draft review"
            } else {
                "Map photos"
            },
            false,
        );
        let summary = format!(
            "{} / {}   {}",
            sheet.complete,
            entries.len(),
            if sheet.drafts { "DRAFTED" } else { "COMPLETE" }
        );
        self.mono([x + 203., y + 38.], 15., green, &summary, false);
        self.rect(x + 21., y + 62., pw - 42., 4., 2., bg);
        if sheet.complete > 0 {
            self.rect(
                x + 21.,
                y + 62.,
                (pw - 42.) * sheet.complete as f32 / entries.len() as f32,
                4.,
                2.,
                green,
            );
        }
        let [lx, ly, lw, lh] = l.list;
        self.rect(lx, ly, lw, lh, 9., bg);
        let narrow = lw < 460.;
        let font = if narrow { 13. } else { 15. };
        for (row, (i, e)) in entries
            .iter()
            .enumerate()
            .skip(sheet.first)
            .take(l.rows)
            .enumerate()
        {
            let top = ly + l.step * row as f32;
            let selected = i == sheet.selected;
            let baseline = top + l.step * 0.5 + font * 0.35;
            if selected || sheet.hover == Hit::Row(i) {
                self.rect(
                    lx + 3.,
                    top + 1.,
                    lw - 11.,
                    l.step - 2.,
                    6.,
                    if selected { hover } else { pane },
                );
            }
            if selected {
                self.rect(lx + 3., top + 5., 3., l.step - 10., 1.5, ICE);
            }
            self.mono([lx + 51., baseline], font, DIM, &(i + 1).to_string(), true);
            self.clipped(
                [lx + 62., baseline],
                font,
                if selected { INK } else { [0.8, 0.86, 0.94, 1.] },
                &e.id,
                lw - 166.,
            );
            let (status, tint) = if e.done {
                if sheet.drafts {
                    ("DRAFT", ICE)
                } else {
                    ("COMPLETE", green)
                }
            } else if Some(i) == sheet.current {
                ("ACTIVE", ICE)
            } else if Some(i) == sheet.next {
                ("NEXT", ICE)
            } else if !e.local {
                ("ONLINE", DIM)
            } else {
                ("PENDING", DIM)
            };
            self.mono([lx + lw - 18., baseline], font, tint, status, true);
        }
        if entries.len() > l.rows {
            let grip = (lh * l.rows as f32 / entries.len() as f32).max(14.);
            let offset = (lh - grip) * sheet.first as f32 / (entries.len() - l.rows) as f32;
            self.rect(lx + lw - 6., ly + offset, 4., grip, 2., DIM);
        }
        let [px, py, tw, th] = l.photo;
        let selected = &entries[sheet.selected];
        if sheet.preview {
            self.quad(l.photo, [0., 0., 1., 1.], [1.; 4], [4., 256., 9., 0.]);
        } else {
            self.rect(px, py, tw, th, 9., bg);
            self.text(
                px + tw * 0.5,
                py + th * 0.5 + 5.,
                15.,
                DIM,
                if selected.done {
                    "Preview unavailable"
                } else {
                    "No photo yet"
                },
                false,
                true,
            );
        }
        self.clipped(
            [l.open[0], py + th + 24.],
            17.,
            INK,
            &selected.id,
            l.open[2],
        );
        let note = if sheet.draft_preview || (selected.done && sheet.drafts) {
            "Draft only  /  Not approved"
        } else if sheet.preview && !selected.done {
            "Older build  /  Needs a shot"
        } else if selected.done {
            "Saved  /  3840 x 2160"
        } else if selected.local {
            "Installed  /  Needs a shot"
        } else {
            "Downloads when opened"
        };
        self.clipped([l.open[0], py + th + 45.], 14., DIM, note, l.open[2]);
        let open = if Some(sheet.selected) == sheet.current {
            "Return to camera"
        } else if selected.done {
            "Retake selected"
        } else {
            "Open selected"
        };
        for (hit, [a, b, ww, hh], label) in [
            (
                Hit::Close,
                l.close,
                if sheet.current.is_some() {
                    "Back"
                } else {
                    "Exit"
                },
            ),
            (Hit::Open, l.open, open),
            (
                Hit::Next,
                l.next,
                if sheet.next.is_some() {
                    "Next unfinished"
                } else {
                    "All finished"
                },
            ),
        ] {
            let primary = hit == Hit::Next && sheet.next.is_some();
            let hot = sheet.hover == hit;
            let fill = if primary {
                if hot { INK } else { MINT }
            } else if hot {
                hover
            } else {
                bg
            };
            self.rect(a, b, ww, hh, 9., fill);
            self.text(
                a + ww * 0.5,
                b + hh * 0.5 + 5.,
                16.,
                if primary { bg } else { INK },
                label,
                false,
                true,
            );
        }
        self.clipped(
            [x + 22., y + ph - 16.],
            14.,
            DIM,
            "Scroll or arrows   /   Enter  Open   /   N  Next unfinished   /   Tab  Back",
            pw - 44.,
        );
    }
    pub fn photo_loading(&mut self, id: &str, label: &str, note: &str, done: usize, count: usize) {
        self.verts.clear();
        let [w, h] = self.screen;
        self.rect(0., 0., w, h, 0., [0.035, 0.060, 0.102, 1.]);
        let x = w / 2.;
        let y = h / 2.;
        self.text(
            x,
            y - 68.,
            16.,
            MINT,
            &format!("MAP PHOTOGRAPHY    /    {done} OF {count} SAVED"),
            false,
            true,
        );
        self.clipped([w * 0.1, y - 16.], 30., INK, id, w * 0.8);
        self.clipped([w * 0.1, y + 24.], 18., ICE, label, w * 0.8);
        self.clipped([w * 0.1, y + 54.], 16., MINT, note, w * 0.8);
        self.text(
            x,
            h - 36.,
            16.,
            DIM,
            "F5  Retry    /    N  Skip    /    Backspace  Previous    /    Esc  Exit",
            false,
            true,
        );
    }
    #[allow(clippy::too_many_arguments)]
    pub fn photo_strip(
        &mut self,
        id: &str,
        done: usize,
        count: usize,
        fov: f32,
        guides: bool,
        hidden: bool,
        note: &str,
    ) {
        self.verts.clear();
        if hidden {
            return;
        }
        let [w, h] = self.screen;
        if guides {
            for i in [1., 2.] {
                let line = [1., 1., 1., 0.35];
                self.rect((w * i / 3.).round(), 0., 1., h, 0., line);
                self.rect(0., (h * i / 3.).round(), w, 1., 0., line);
            }
        }
        let width = (w - 32.).min(1110.);
        let x = (w - width) * 0.5;
        let y = h - 104.;
        self.rect(x, y, width, 85., 13., WELL);
        self.label(
            x + 18.,
            y + 26.,
            14.,
            MINT,
            &format!("4K    /    {done} OF {count}"),
        );
        self.clipped([x + 18., y + 54.], 20., INK, id, width - 310.);
        let right = x + width - 217.;
        self.rect(right, y + 13., 201., 40., 9., MINT);
        self.text(
            right + 100.,
            y + 39.,
            17.,
            [0.04, 0.1, 0.14, 1.],
            "Click / F9   Save + next",
            false,
            true,
        );
        self.label(right - 76., y + 39., 15., ICE, &format!("{fov:.0} FOV"));
        let keys = if width >= 940. {
            "Tab  Photo list    WASD  Fly    Space / Ctrl  Height    Wheel  Zoom    Q / E  Spots    G  Grid    H  Hide    N  Skip    Backspace  Back    Esc  Exit"
        } else {
            "Tab  List   WASD  Fly   Q / E  Spots   Wheel  Zoom   G  Grid   H  Hide   N  Skip   Esc  Exit"
        };
        self.clipped([x + 18., y + 74.], 14., DIM, keys, width - 36.);
        self.rect(
            x + 12.,
            y + 83.,
            (width - 24.) * done as f32 / count.max(1) as f32,
            2.,
            1.,
            MINT,
        );
        if !note.is_empty() {
            let n = (self.width(16., note) + 32.).min(width);
            self.rect(x, y - 43., n, 34., 8., WELL);
            self.clipped([x + 16., y - 20.], 16., ICE, note, n - 32.);
        }
    }
}
