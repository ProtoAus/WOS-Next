// SPDX-License-Identifier: GPL-2.0-or-later
use super::{DIM, ICE, INK, Ui, WELL, window::MINT};

impl Ui {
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
            "WASD  Fly    Space / Ctrl  Height    Shift / Alt  Speed    Wheel  Zoom    Q / E  Spots    G  Grid    H  Hide    N  Skip    Backspace  Back    Esc  Exit"
        } else {
            "WASD  Fly   Q / E  Spots   Wheel  Zoom   G  Grid   H  Hide   N  Skip   Backspace  Back   Esc  Exit"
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
