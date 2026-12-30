// SPDX-License-Identifier: GPL-2.0-or-later
//! Screen edges first, then the centre lines and the other parts.
use super::{MARGIN, Rect};

/// Space between two cards of the HUD.
const GAP: f32 = 8.;
/// Parts this close across the other axis can be put side by side.
const NEAR: f32 = 48.;

pub struct Snapped {
    pub low: [f32; 2],
    pub dock: [Option<bool>; 2],
    pub guides: [Option<f32>; 2],
}

pub fn snap(
    want: [f32; 2],
    size: [f32; 2],
    screen: [f32; 2],
    inset: f32,
    others: &[Rect],
    free: bool,
) -> Snapped {
    let low: [f32; 2] = std::array::from_fn(|i| {
        want[i]
            .min(screen[i] - inset - size[i])
            .max(inset.min((screen[i] - size[i]).max(0.) * 0.5))
    });
    let mut out = Snapped {
        low,
        dock: [None; 2],
        guides: [None; 2],
    };
    if free {
        return out;
    }
    // About a finger's width of the mouse on any screen.
    let reach = (screen[1] / 110.).clamp(8., 20.);
    for i in 0..2 {
        let far = screen[i] - MARGIN - size[i];
        if low[i] <= MARGIN + reach || low[i] >= far - reach {
            let end = low[i] - MARGIN > far - low[i];
            out.dock[i] = Some(end);
            out.low[i] = if end { far } else { MARGIN };
            out.guides[i] = Some(if end { screen[i] - MARGIN } else { MARGIN });
            continue;
        }
        let mut best = reach;
        let mut test = |target: f32, line: f32| {
            let d = (target - low[i]).abs();
            if d < best {
                best = d;
                out.low[i] = target;
                out.guides[i] = Some(line);
            }
        };
        let middle = screen[i] * 0.5;
        test(middle - size[i] * 0.5, middle);
        for r in others {
            let (a, b) = (r[i], r[i] + r[i + 2]);
            test(a, a);
            test(b - size[i], b);
            test((a + b - size[i]) * 0.5, (a + b) * 0.5);
            let j = 1 - i;
            if low[j] < r[j] + r[j + 2] + NEAR && low[j] + size[j] > r[j] - NEAR {
                test(b + GAP, b);
                test(a - GAP - size[i], a);
            }
        }
    }
    out
}
