// SPDX-License-Identifier: GPL-2.0-or-later
//! The same bar and input as a demo. Only the visual cursor moves; there's no
//! command recording, save point or way to take over a simulated player's run.
use super::{Finder, Mode};
use crate::{
    console::{Console, watch::SPEEDS},
    telemetry::STEP,
};

impl Finder {
    pub fn speed(&self) -> f32 {
        self.speed_index.map_or(1., |i| SPEEDS[i])
    }
    pub(super) fn set_speed(&mut self, value: f32) {
        if let Some(i) = SPEEDS.iter().position(|&x| x == value) {
            self.speed_index = Some(i);
        }
    }

    pub(super) fn sync_transport(&self, c: &mut Console) {
        c.show_tas(
            self.observing() && self.frame.as_ref().is_some_and(|b| b.final_line()),
            self.speed(),
        );
        if c.watch.tas {
            c.watch.idle(self.paused);
        }
    }

    pub(crate) fn transport(&mut self, command: &str) {
        let Some(b) = self.frame.as_ref().filter(|b| b.final_line()) else {
            return;
        };
        let end = (b.lead.len() - 1) as f32;
        let (cmd, arg) = command.split_once(' ').unwrap_or((command, ""));
        match cmd {
            "close" => *self = Self::default(),
            "camera" => {
                let next = self.camera.next();
                // Play is reached explicitly from SurfLab. Cycling spectator
                // cameras shouldn't return the pointer to live movement.
                self.set_camera(if next == Mode::Player {
                    Mode::Chase
                } else {
                    next
                });
            }
            "pause" | "replay" => {
                let _ = self.control(cmd);
            }
            _ => {
                let Ok(value) = arg.parse::<f32>() else {
                    return;
                };
                if !value.is_finite() {
                    return;
                }
                let at = match cmd {
                    "to" => value * end,
                    "tick" => self.cursor.floor() + value,
                    "skip" => self.cursor + value / STEP.as_secs_f32(),
                    "speed" => {
                        self.set_speed(value);
                        return;
                    }
                    _ => return,
                };
                self.cursor = at.clamp(0., end);
                self.paused = true;
            }
        }
    }
}
