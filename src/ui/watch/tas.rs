// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Console, DIM, GOLD, GREEN, Game, HOVER, Hit, ICE, INK, Layout, SMALL, TEXT, Ui, WELL, alpha,
    clock,
};
use crate::{
    console::picker::Rect,
    play::{finder::Target, tas::Submission},
    telemetry::STEP,
    ui::window::MINT,
};
use wosnext::labfeed::Phase;

impl Ui {
    pub(in crate::ui) fn submit_button(&mut self, r: Rect, status: Submission, hover: bool) {
        let label = match status {
            Submission::Uploading => "WOS...",
            Submission::Published => "Public",
            Submission::Pending => "Review",
            Submission::Unavailable => return,
            Submission::Ready if r[2] < 110. => "WOS...",
            Submission::Ready => "Post to WOS",
        };
        let (bg, fg) = if status == Submission::Ready {
            (if hover { ICE } else { MINT }, WELL)
        } else {
            (WELL, DIM)
        };
        self.button(r, label, bg, fg);
    }
    pub(super) fn tas_viewer(&mut self, c: &Console, g: &Game, l: &Layout) {
        let f = &g.finder;
        let (Some(target), Some(b)) = (f.target, &f.frame) else {
            return;
        };
        let [x, y, _, h] = l.panel;
        let base = l.close[1] + 20.;
        let end = (b.lead.len() - 1) as f32;
        let cursor = f.cursor.min(end);
        let zero = b.zero as f32;
        let time = |at: f32| f64::from((at - zero).max(0.)) * STEP.as_secs_f64();
        let (status, colour) = if b.phase != Phase::Verified {
            ("Partial", GOLD)
        } else if f.public_replay {
            ("WOS TAS", GREEN)
        } else if matches!(target, Target::Bonus(_)) {
            ("Bonus TAS", GREEN)
        } else {
            ("Verified TAS", GREEN)
        };
        let title = target.label();
        self.label(x + 14., base, TEXT, INK, &title);
        let left = x + 28. + self.width(TEXT, &title);
        self.label(left, base, TEXT, colour, status);
        let left = left + 14. + self.width(TEXT, status);
        let detail = format!("{:.0} u/s", b.lead[cursor as usize].speed);
        self.clipped(
            [left, base],
            SMALL,
            DIM,
            &detail,
            (l.slower[0] - 12. - left).max(0.),
        );
        self.transport(c, l, !f.paused, f.speed(), f.camera.label());
        let [lx, ly, lw, lh] = l.line;
        let mid = ly + lh * 0.5;
        let at = |i: f32| lx + lw * i / end.max(1.);
        self.rect(lx, mid - 3., at(cursor) - lx, 6., 3., colour);
        self.rect(at(zero).round(), mid - 6., 2., 12., 0., alpha(INK, 0.75));
        self.viewer_cursor(l, at(cursor), [time(cursor), time(end)]);
        let hover = c.watch.hover == Hit::Save;
        self.button(
            l.save,
            "Replay",
            if hover { ICE } else { HOVER },
            if hover { WELL } else { INK },
        );
        self.submit_button(l.go, g.submission(), c.watch.hover == Hit::Go);
        let hint = if let Some(p) = c.watch.pointed {
            clock(time(p * end))
        } else if c.watch.hover == Hit::Go {
            match g.submission() {
                Submission::Ready => "Public WOS TAS. Sign in with Steam and confirm on WOS.",
                Submission::Published => "Published on WOS. Open Tab > TAS to see public times.",
                Submission::Pending => "WOS received this run. Waiting for review.",
                Submission::Uploading => "Confirm your public upload in the WOS window.",
                Submission::Unavailable => "Requires a finished search and an online connection.",
            }
            .into()
        } else if f.camera == crate::play::finder::Mode::Free {
            "Hold right mouse to fly   /   F camera   /   Esc closes".into()
        } else {
            "Space pause     F camera     Tab leaderboard     Esc close".into()
        };
        self.clipped(
            [lx, y + h - 13.],
            13.,
            DIM,
            &hint,
            (l.save[0] - 12. - lx).max(0.),
        );
    }
}
