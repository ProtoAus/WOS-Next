// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Console, Ui, View};
use crate::{
    play::finder::{Finder, Target},
    ui::{CARD, DIM, GOLD, ICE, INK, WELL, alpha, watch::GREEN},
};
use wosnext::labfeed::Phase;

impl Ui {
    pub(super) fn finder_overlay(&mut self, c: &Console, view: &View, f: &Finder) {
        let Some(route) = f.target else {
            return;
        };
        let mut progress = 0.;
        let (colour, status, detail) = if let Some(b) = &f.frame {
            self.lab_paths(view, b, f.cursor);
            if b.final_line() {
                // Spectators already have the demo transport. Keep the compact
                // HUD only when riding alongside a line.
                if c.watch.tas {
                    return;
                }
                let elapsed = (b.lead.len() - 1 - b.zero) as f32 * 0.015;
                let at = (f.cursor as usize).min(b.lead.len() - 1);
                progress = f.cursor / b.lead.len() as f32;
                let (col, phase) = if b.phase == Phase::Verified {
                    let kind = if f.public_replay {
                        "WOS TAS"
                    } else if f.local_guide {
                        "Local finish"
                    } else if matches!(route, Target::Bonus(_)) {
                        "Bonus"
                    } else {
                        "Finish"
                    };
                    (GREEN, format!("{kind}  {elapsed:.3}s"))
                } else {
                    (GOLD, "Partial  /  no finish".into())
                };
                let state = if f.paused {
                    "Paused".to_string()
                } else {
                    format!("{}x", f.speed())
                };
                (
                    col,
                    phase,
                    format!(
                        "{}    {state}    {:.0} u/s    {}",
                        f.camera.label(),
                        f.sample().map_or(0., |p| p.speed),
                        if at < b.zero {
                            "Run-up".to_owned()
                        } else {
                            format!("{:.2} s", (at - b.zero) as f32 * 0.015)
                        }
                    ),
                )
            } else {
                progress = b.round as f32 / wosnext::labfeed::ROUNDS as f32;
                (
                    ICE,
                    "Searching".into(),
                    format!("{} paths   /   {} ticks", b.kept, b.steps),
                )
            }
        } else {
            (ICE, "Preparing".into(), "Reading the ramps...".into())
        };
        let scale = self.line_scale().min(1.35);
        let w = (376. * scale).min(self.screen[0] - 20.);
        let x = (self.screen[0] - w) * 0.5;
        let [tx, ty, tw, th] = self.place(c).spot(crate::ui::Part::Timer).rect;
        let y = if c.on("hud_timer") && tx < x + w && tx + tw > x && ty < 14. + 63. * scale {
            (ty + th + 8.).min(self.screen[1] - 63. * scale)
        } else {
            14.
        };
        self.rect(x, y, w, 63. * scale, CARD, alpha(WELL, 0.94));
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
        if let Some(b) = &f.frame
            && b.final_line()
        {
            let at = |i: f32| x + 12. * scale + (w - 24. * scale) * i / b.lead.len() as f32;
            self.rect(
                at(b.zero as f32),
                y + 50. * scale,
                2. * scale,
                9. * scale,
                0.,
                GOLD,
            );
            self.rect(
                at(f.cursor) - 3. * scale,
                y + 51. * scale,
                7. * scale,
                7. * scale,
                3.5 * scale,
                INK,
            );
        }
        self.text(
            x + 13. * scale,
            y + 21. * scale,
            15. * scale,
            INK,
            &format!("SurfLab    {}", route.label()),
            false,
            false,
        );
        self.text(
            x + 212. * scale,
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
