// SPDX-License-Identifier: GPL-2.0-or-later
//! A route picker, not another transport: leave scrubbing and rate to the demo bar.
use super::{
    CARD, DIM, GOLD, ICE, INK, Ui, WELL, alpha,
    window::{BODY, HOVER, Look, MINT, SELECTED, SMALL},
};
use crate::{
    console::{
        lab::{Hit, Lab, Layout},
        picker::Rect,
    },
    play::{
        finder::{Mode, Target},
        saves::clock,
        tas::{Board, Submission},
    },
    telemetry::STEP,
};
use wosnext::labfeed::Phase;

impl Ui {
    pub(super) fn surf_lab(&mut self, l: &Lab, tas: &Board, hover: u8, look: Look) {
        let panel = l.panel;
        let geo = Layout::new(panel);
        self.window(panel, "SurfLab", (&l.map, DIM), hover, look);
        let Some(&target) = l.routes.get(l.selected) else {
            return;
        };
        let [x, y, w, h] = geo.side;
        self.rect(x, y, w, h, CARD, alpha(WELL, 0.7));
        for (i, route) in l.routes.iter().enumerate().skip(l.first).take(geo.rows) {
            let r = geo.slot(i - l.first);
            self.row(r, i == l.selected, l.hover == Hit::Route(i));
            let label = if l.untimed {
                "Free play".into()
            } else {
                route.label()
            };
            self.label(
                x + 13.,
                r[1] + r[3] / 2. + 5.,
                BODY,
                if i == l.selected { ICE } else { INK },
                &label,
            );
            if Some(*route) == l.status.target {
                let col = match l.status.result {
                    Some((Phase::Verified, _)) => MINT,
                    Some(_) => GOLD,
                    None => ICE,
                };
                self.rect(x + w - 22., r[1] + r[3] / 2. - 4., 8., 8., 4., col);
            }
        }
        if l.routes.len() > geo.rows {
            self.text(
                x + w / 2.,
                y + h + 27.,
                SMALL,
                DIM,
                &format!("{} / {}", l.selected + 1, l.routes.len()),
                false,
                true,
            );
        }
        let [x, y, w, h] = geo.content;
        let active = l.current();
        let label = if l.untimed {
            "Free play".into()
        } else if target == Target::Main {
            "Main course".into()
        } else {
            target.label()
        };
        self.title(
            [x, y + 28.],
            if geo.compact { 21. } else { 25. },
            INK,
            &label,
            false,
        );
        let (status, colour) = if !active {
            ("Ready", DIM)
        } else if l.status.searching {
            ("Searching", ICE)
        } else {
            match l.status.result {
                Some((Phase::Verified, _)) if l.local => ("Local finish", MINT),
                Some((Phase::Verified, _)) if matches!(target, Target::Bonus(_)) => {
                    ("Bonus finish", MINT)
                }
                Some((Phase::Verified, _)) => ("Verified finish", MINT),
                _ => ("Partial line", GOLD),
            }
        };
        self.align_right(x + w - 4., y + 26., SMALL, colour, status);
        let primary;
        let details = if active && l.status.searching {
            if let Some((paths, ticks)) = l.status.progress {
                primary = format!("{paths} paths    /    {ticks} ticks simulated");
                &primary
            } else {
                "Reading the ramps..."
            }
        } else if let Some((phase, ticks)) = l.status.result.filter(|_| active) {
            let result = if phase == Phase::Partial {
                "Partial replay"
            } else {
                "Finish time"
            };
            primary = format!(
                "{result}   {:.3} s    /    {ticks} ticks",
                ticks as f64 * STEP.as_secs_f64()
            );
            &primary
        } else {
            match target {
                Target::Main if l.untimed => "Explore from spawn. No timer or finish on this map.",
                Target::Main => "Search from the first start through the whole course.",
                Target::Stage(_) => "Find a line from a fresh start on this stage.",
                Target::Bonus(_) => "Search the bonus track from its own start.",
            }
        };
        self.clipped(
            [x, y + if geo.compact { 54. } else { 62. }],
            BODY,
            INK,
            details,
            w,
        );
        let detail = if active && l.status.searching {
            "Close this window to watch the search live."
        } else if active && !l.status.memory_note.is_empty() {
            l.status.memory_note
        } else if active && l.status.result.is_some() {
            "Practise starts an unranked attempt."
        } else if l.status.target.is_some() && !active {
            "Starting a new search replaces the current guide."
        } else {
            if l.untimed {
                "Free play is not saved."
            } else {
                "Find starts fresh. Timed lines save automatically."
            }
        };
        self.clipped(
            [x, y + if geo.compact { 76. } else { 88. }],
            SMALL,
            DIM,
            detail,
            w,
        );
        let (area, describe_camera) = geo.standings(l);
        if l.local {
            let [x, y, w, h] = area;
            if h >= 24. {
                self.clipped(
                    [x, y + 18.],
                    SMALL,
                    DIM,
                    "Local practice only. No WOS TAS submission.",
                    w,
                );
            }
        } else {
            self.lab_times(area, tas, target);
        }
        let cam_y = y + h - 33.;
        if describe_camera {
            self.label(x, cam_y - 50., BODY, INK, "Camera");
            self.clipped(
                [x, cam_y - 24.],
                SMALL,
                DIM,
                match l.camera {
                    Mode::First => "See where the rider looks, including turns and crouches.",
                    Mode::Chase => "Follow the rider from behind.",
                    Mode::Start => "Watch the launch from the starting platform.",
                    Mode::Free => "Fly with WASD. Hold right mouse to look around.",
                    Mode::Player => "Control your own rider with the line as a guide.",
                },
                w,
            );
        }
        geo.controls(l, |r, hit, text| {
            let primary = matches!(hit, Hit::Find | Hit::Watch);
            let selected = hit == Hit::Camera(l.camera);
            let over = l.hover == hit;
            let (bg, fg) = if primary {
                (if over { INK } else { ICE }, WELL)
            } else if selected {
                (SELECTED, ICE)
            } else if over {
                (HOVER, ICE)
            } else {
                (WELL, INK)
            };
            self.button(r, text, bg, fg);
        });
        let help = if let Some(message) = &l.error {
            message.as_str()
        } else if l.hover == Hit::Deep {
            "D   Search stage by stage. Can take several minutes."
        } else if l.hover == Hit::Load {
            "L   Replay the saved line from rest. No posting."
        } else if l.hover == Hit::Resume {
            "R   Try new exits from saved approaches. No posting."
        } else if l.hover == Hit::Submit {
            "Publish this TAS? Sign in and confirm on WOS."
        } else if l.hover == Hit::Practice {
            "Leave your attempt and ride alongside this guide."
        } else if active && l.status.submission == Submission::Uploading {
            "Confirm this public TAS in the WOS window."
        } else if active && l.status.submission == Submission::Published {
            "Published on WOS. Tab > TAS for public runs."
        } else if active && l.status.submission == Submission::Pending {
            "Submitted to WOS. Waiting for review."
        } else if active && l.status.searching {
            "Esc   Watch search      H   Cancel"
        } else if active {
            "Enter   Replay      P   Practise      H   Hide      Esc   Close"
        } else if geo.compact {
            "Up/Down   Route     Enter   Find     Esc   Close"
        } else {
            "Up/Down   Route     C   Camera     Enter   Find     Esc   Close"
        };
        self.clipped(
            [x, y + h + 27.],
            SMALL,
            if l.error.is_some() { GOLD } else { DIM },
            help,
            w,
        );
    }

    /// Read-only preview. Full standings and replay actions belong to Tab.
    fn lab_times(&mut self, [x, y, w, h]: Rect, tas: &Board, target: Target) {
        let leg = target.leg();
        let rows = tas.rows(leg);
        if h < 46. {
            return;
        }
        if rows.is_empty() {
            self.clipped([x, y + 18.], SMALL, DIM, tas.empty(leg), w);
            return;
        }
        self.label(x, y + 16., BODY, INK, "WOS TAS");
        self.align_right(x + w, y + 16., SMALL, DIM, "F5   Refresh");
        let capacity = (((h - 24.) / 22.) as usize).min(3);
        let line = ((h - 24.) / capacity as f32).min(30.);
        let top = y + 24.;
        self.rect(
            x,
            top,
            w,
            line * rows.len().min(capacity) as f32,
            CARD,
            alpha(WELL, 0.7),
        );
        for (i, entry) in rows.iter().take(capacity).enumerate() {
            let base = (top + line * (i as f32 + 0.5)).round() + 5.;
            let time = clock(entry.ticks as f64 * STEP.as_secs_f64());
            self.label(x + 12., base, SMALL, DIM, &(i + 1).to_string());
            self.player_icon([x + 40., base - 15., 19., 19.], &entry.player, None, 1.);
            self.clipped(
                [x + 65., base],
                BODY,
                INK,
                &entry.player,
                w - 93. - self.width(BODY, &time),
            );
            self.align_right(
                x + w - 12.,
                base,
                BODY,
                if i == 0 { GOLD } else { INK },
                &time,
            );
        }
    }
}
