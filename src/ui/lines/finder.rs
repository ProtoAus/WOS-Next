// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Console, Ui, View};
use crate::{
    play::finder::Finder,
    ui::{DIM, GOLD, ICE, INK},
};
use wosnext::labfeed::Phase;

impl Ui {
    pub(super) fn finder_overlay(&mut self, c: &Console, view: &View, f: &Finder) {
        let stage = f.stage;
        let mut progress = 0.;
        let (colour, status, detail) = if let Some(b) = &f.frame {
            self.lab_paths(view, b, f.cursor);
            if b.final_line() {
                let elapsed = (b.lead.len() - 1 - b.zero) as f32 * 0.015;
                let at = (f.cursor as usize).min(b.lead.len() - 1);
                progress = f.cursor / b.lead.len() as f32;
                let (col, phase) = if b.phase == Phase::Verified {
                    ([0.35, 1., 0.71, 1.], format!("Verified  {elapsed:.3}s"))
                } else {
                    (GOLD, "Partial  /  no finish".into())
                };
                let state = if f.paused {
                    "Paused"
                } else if f.slow {
                    "0.5x"
                } else if at < b.zero {
                    "Approach"
                } else {
                    "Guide"
                };
                (
                    col,
                    phase,
                    format!("{state}   {:.0} u/s     Tab  /  controls", b.lead[at].speed),
                )
            } else {
                progress = b.round as f32 / 96.;
                (
                    ICE,
                    "Searching".into(),
                    format!(
                        "{} paths   /   {} ticks     Tab  /  cancel",
                        b.kept, b.steps
                    ),
                )
            }
        } else {
            (
                ICE,
                "Preparing".into(),
                "Reading the ramps...     Tab  /  cancel".into(),
            )
        };
        let scale = self.line_scale().min(1.35);
        let w = (320. * scale).min(self.screen[0] - 20.);
        let x = (self.screen[0] - w) * 0.5;
        let [tx, ty, tw, th] = self.place(c).spot(crate::ui::Part::Timer).rect;
        let y = if c.on("hud_timer") && tx < x + w && tx + tw > x && ty < 14. + 63. * scale {
            (ty + th + 8.).min(self.screen[1] - 63. * scale)
        } else {
            14.
        };
        self.rect(
            x,
            y,
            w,
            63. * scale,
            8. * scale,
            [0.023, 0.039, 0.074, 0.93],
        );
        self.rect(
            x + 12. * scale,
            y + 53. * scale,
            w - 24. * scale,
            3. * scale,
            1.,
            [0.17, 0.23, 0.34, 1.],
        );
        self.rect(
            x + 12. * scale,
            y + 53. * scale,
            (w - 24. * scale) * progress.max(0.01),
            3. * scale,
            1.,
            colour,
        );
        self.text(
            x + 13. * scale,
            y + 21. * scale,
            15. * scale,
            INK,
            &format!("Surf Finder   S{stage}"),
            false,
            false,
        );
        self.text(
            x + 148. * scale,
            y + 21. * scale,
            15. * scale,
            colour,
            &status,
            false,
            false,
        );
        self.text(
            x + 13. * scale,
            y + 42. * scale,
            14. * scale,
            DIM,
            &detail,
            false,
            false,
        );
    }
}
