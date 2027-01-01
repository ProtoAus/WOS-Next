// SPDX-License-Identifier: GPL-2.0-or-later
//! Where each movable HUD part is. Drawing and the editor (`hud_edit`) both
//! ask here, so the box you drag is always the part you see.
use super::{FPS_HEIGHT, HUD_GAP, HUD_MARGIN, panels, strafe, timer};
use crate::{
    console::{Console, picker::Rect},
    telemetry::Mode,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Timer,
    Speed,
    Strafe,
    Board,
    Boarding,
    Keys,
    Mouse,
    Fps,
    Net,
    Frames,
    Budget,
    Pipeline,
}
use Part::*;
pub const PARTS: [Part; 12] = [
    Timer, Speed, Strafe, Board, Boarding, Keys, Mouse, Fps, Net, Frames, Budget, Pipeline,
];

/// A setting this close to 0 or 1 means "at that edge", at any screen size.
/// Not exactly 0: that is the old automatic place of the keys.
pub const DOCK: f32 = 0.0005;

const MOUSE_HOME: [f32; 2] = [0.7281, 0.7831];

impl Part {
    pub fn vars(self) -> [&'static str; 2] {
        match self {
            Timer => ["hud_timer_x", "hud_timer_y"],
            Speed => ["hud_speed_x", "hud_speed_y"],
            Strafe => ["hud_strafe_x", "hud_strafe_y"],
            Board => ["hud_board_x", "hud_board_y"],
            Boarding => ["hud_boarding_x", "hud_boarding_y"],
            Keys => ["hud_keys_x", "hud_keys_y"],
            Mouse => ["hud_mouse_x", "hud_mouse_y"],
            Fps => ["hud_fps_x", "hud_fps_y"],
            Net => ["hud_net_x", "hud_net_y"],
            Frames => ["hud_frametime_x", "hud_frametime_y"],
            Budget => ["hud_budget_x", "hud_budget_y"],
            Pipeline => ["hud_pipeline_x", "hud_pipeline_y"],
        }
    }
    /// The diagnostic cards. Their settings divide the free space, so 0.5 is
    /// the middle and 1 the far edge whatever their size.
    fn card(self) -> bool {
        matches!(self, Fps | Net | Frames | Budget | Pipeline)
    }
    /// How close to the screen's edge a part may come.
    pub fn inset(self) -> f32 {
        if self.card() || self == Timer {
            HUD_MARGIN
        } else {
            0.
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// The point the settings mark, for drawing.
    pub at: [f32; 2],
    pub rect: Rect,
}

/// Size of a part and the marked point inside it.
#[derive(Clone, Copy)]
struct Shape {
    size: [f32; 2],
    mark: [f32; 2],
}

pub struct Place<'a> {
    pub c: &'a Console,
    pub screen: [f32; 2],
    pub mode: Mode,
    /// First free line of the left column, below the FPS and position rows.
    pub column: f32,
}

fn docked(v: f32) -> Option<bool> {
    if (0. ..=DOCK).contains(&v) {
        Some(false)
    } else if v >= 1. - DOCK {
        Some(true)
    } else {
        None
    }
}
fn along(v: f32, mark: f32, size: f32, screen: f32, inset: f32) -> f32 {
    let at = match docked(v) {
        Some(false) => HUD_MARGIN + mark,
        Some(true) => screen - HUD_MARGIN - size + mark,
        None => v * screen,
    };
    at.min(screen - inset - size + mark).max(inset + mark)
}

impl<'a> Place<'a> {
    /// What the settings alone say; the editor's view.
    pub fn new(c: &'a Console) -> Self {
        let mut place = Self {
            c,
            screen: c.screen(),
            mode: Mode::read(c),
            column: HUD_MARGIN,
        };
        if !c.level.is_empty() {
            if c.on("showfps") {
                place.column += place.fps_row();
            }
            if c.on("cl_drawhud") {
                place.column += 22. * f32::from(u8::from(c.on("cl_showpos")));
                place.column += 22. * f32::from(u8::from(c.on("r_speeds")));
            }
        }
        place
    }
    fn value(&self, part: Part) -> [f32; 2] {
        part.vars().map(|k| self.c.num(k))
    }
    /// Height the FPS card takes from the left column: none once moved away.
    pub fn fps_row(&self) -> f32 {
        if self.value(Fps).map(docked) == [Some(false); 2] {
            FPS_HEIGHT + HUD_GAP
        } else {
            0.
        }
    }
    fn shape(&self, part: Part) -> Shape {
        let c = self.c;
        let scale = c.num("hud_scale");
        let (size, mark) = match part {
            Timer => {
                let s = timer::Size::new(scale, self.screen[0], c.hud.stage_row.get());
                ([s.w, s.h], [s.w * 0.5, 0.])
            }
            Speed => {
                let (big, small) = (64. * scale, 48. * scale);
                let mode = c.num("hud_speed_show");
                let speed = c.on("hud_speed") && mode != 2.;
                let energy = c.on("hud_energy") && mode != 0.;
                // Bebas Neue: capitals are 0.7 of the size, digits 0.4 wide.
                let above = big.clamp(16., 120.) * 0.72;
                let below = if (energy || !speed) && mode != 2. {
                    44. * scale
                } else {
                    0.
                };
                let w = (small.clamp(16., 120.) * 2.4).max(big.clamp(16., 120.) * 1.7);
                ([w, above + below + 3.], [w * 0.5, above])
            }
            Strafe => {
                let s = strafe::Bar::new(c, self.screen[0]);
                let above = if s.above { 15. } else { 2. } * s.unit;
                let below = if s.below {
                    4. * s.unit + 1.1 * s.size
                } else {
                    2. * s.unit
                };
                ([s.width, above + s.height + below], [s.width * 0.5, above])
            }
            Board => {
                let px = (20. * scale).clamp(12., 38.);
                let w = px * if c.on("hud_board_words") { 10. } else { 8. };
                let h = px * 0.8 + 24. * scale + 6.;
                // The text sits 46 pixels below its anchor.
                ([w, h], [w * 0.5, px * 0.8 - 46.])
            }
            Boarding => {
                let px = (17. * scale).clamp(12., 38.);
                ([px * 13., px * 0.8 + 24. * scale + 6.], [0., px * 0.8])
            }
            Keys => {
                let k = self.keys();
                let low = k.bar + k.gap;
                ([3. * k.step + low + k.bar, k.height], [low, 0.])
            }
            Mouse => {
                let h = self.keys().height;
                ([(1.6 * h).round(), h.round()], [0.; 2])
            }
            Fps => {
                let w = if c.num("showfps") >= 2. { 202. } else { 118. };
                ([w, FPS_HEIGHT], [0.; 2])
            }
            Net => ([panels::W, panels::graph_height(self.mode.graph)], [0.; 2]),
            Frames => ([panels::W, panels::FRAME_HEIGHT], [0.; 2]),
            Budget => (
                [panels::W, panels::budget_height(self.mode.budget)],
                [0.; 2],
            ),
            Pipeline => (
                [panels::W, panels::pipeline_height(self.mode.pipeline)],
                [0.; 2],
            ),
        };
        Shape { size, mark }
    }
    pub fn spot(&self, part: Part) -> Spot {
        let shape = self.shape(part);
        let mut v = self.value(part);
        // Preserve any hand-placed HUD. Only move the centred factory
        // instruments out of the rider silhouette in third person.
        if self.c.chase.following()
            && !self.c.hud.open
            && !self.c.watch.open
            && matches!(part, Speed | Strafe)
            && part.vars().into_iter().all(|k| self.c.standard(k))
        {
            v[1] = if part == Speed { 0.84 } else { 0.26 };
        }
        let at = match part {
            Keys if v[0] == 0. => self.keys_auto(),
            Mouse => self.mouse(shape),
            Budget | Pipeline if v[0] < 0. || v[1] < 0. => self.stacked(part, shape.size[1]),
            _ if part.card() => std::array::from_fn(|i| {
                let room = self.screen[i] - shape.size[i] - 2. * HUD_MARGIN;
                let v = match docked(v[i]) {
                    Some(far) => f32::from(u8::from(far)),
                    None => v[i],
                };
                (HUD_MARGIN + v * room.max(0.)).round()
            }),
            _ => std::array::from_fn(|i| {
                along(
                    v[i],
                    shape.mark[i],
                    shape.size[i],
                    self.screen[i],
                    part.inset(),
                )
            }),
        };
        let [x, y] = std::array::from_fn(|i| at[i] - shape.mark[i]);
        Spot {
            at,
            rect: [x, y, shape.size[0], shape.size[1]],
        }
    }
    /// The settings that put a part's top left corner at `low`. A docked axis
    /// (false: left or top, true: right or bottom) stays there on any screen.
    pub fn settings(&self, part: Part, low: [f32; 2], dock: [Option<bool>; 2]) -> [f32; 2] {
        let Shape { size, mark } = self.shape(part);
        std::array::from_fn(|i| match dock[i] {
            Some(true) => 1.,
            Some(false) if part == Keys => DOCK,
            Some(false) => 0.,
            None => {
                let v = if part.card() {
                    let room = self.screen[i] - size[i] - 2. * HUD_MARGIN;
                    (low[i] - HUD_MARGIN) / room.max(1.)
                } else {
                    (low[i] + mark[i]) / self.screen[i]
                };
                // Free, but never by accident the value of an edge.
                v.clamp(2. * DOCK, 1. - 2. * DOCK)
            }
        })
    }

    /// Diagnostics nobody moved: the left column, top to bottom.
    fn stacked(&self, part: Part, h: f32) -> [f32; 2] {
        let mut y = self.column;
        if part == Budget {
            return [HUD_MARGIN, y];
        }
        if self.mode.budget != 0 && self.value(Budget).iter().any(|v| *v < 0.) {
            y += panels::budget_height(self.mode.budget) + HUD_GAP;
        }
        let graph = if self.mode.graph != 0 && self.spot(Net).rect[0] < HUD_MARGIN + panels::W {
            panels::graph_height(self.mode.graph)
        } else {
            0.
        };
        // At 720p a full budget and the tick graph leave no room for the
        // pipeline panel on the left. Use the right stack.
        let [sw, sh] = self.screen;
        if sw >= 2. * panels::W + 3. * HUD_MARGIN && y + h + graph + 2. * HUD_MARGIN > sh {
            let corner = self.value(Frames).map(docked) == [Some(true), Some(false)];
            let top = if self.mode.times && corner {
                panels::FRAME_HEIGHT + HUD_GAP
            } else {
                0.
            };
            return [sw - panels::W - HUD_MARGIN, HUD_MARGIN + top];
        }
        [HUD_MARGIN, y]
    }

    pub fn keys(&self) -> KeyBlock {
        let [sw, sh] = self.screen;
        let m = self.c.num("hud_keys_size");
        let unit = (2. * self.c.num("hud_scale"))
            .min(sw / (90. * m))
            .min(sh / (52. * m))
            * m;
        let key = 16. * unit;
        let gap = 2. * unit;
        let step = key + gap;
        KeyBlock {
            unit,
            key,
            gap,
            bar: 4. * unit,
            step,
            height: 2. * step + key,
        }
    }
    /// WOS: the same gap to the right edge as to the bottom.
    fn keys_auto(&self) -> [f32; 2] {
        let [sw, sh] = self.screen;
        let k = self.keys();
        let y = self.c.num("hud_keys_y") * sh;
        let pad = (sh - y - k.height / self.c.num("hud_keys_size")).max(0.);
        let right = sw - 3. * k.step - k.bar;
        [
            (right - pad).clamp(k.bar + k.gap, right),
            (sh - pad - k.height).min(sh - k.height),
        ]
    }
    /// Next to the keys when asked to (-1) or when it would cover them. Hidden
    /// keys are in nobody's way, but the usual place is the same without them.
    fn mouse(&self, Shape { size: [w, h], .. }: Shape) -> [f32; 2] {
        let [sw, sh] = self.screen;
        let k = self.keys();
        let [x, y] = self.spot(Keys).at;
        let [mut px, mut py] = std::array::from_fn(|i| {
            let v = self.value(Mouse)[i];
            match docked(v) {
                Some(_) => along(v, 0., [w, h][i], self.screen[i], 0.),
                None => v * self.screen[i],
            }
        });
        let dodge = self.c.on("hud_keys") || self.value(Mouse) == MOUSE_HOME;
        if px < 0.
            || py < 0.
            || dodge
                && px < x + 3. * k.step + k.bar
                && px + w > x - k.bar - k.gap
                && py < y + k.height
                && py + h > y
        {
            px = x - k.bar - 2. * k.gap - w;
            if px < 0. {
                px = x + 3. * k.step + k.bar + k.gap;
            }
            py = y;
        }
        [px.round().clamp(0., sw - w), py.round().clamp(0., sh - h)]
    }
}

#[derive(Clone, Copy)]
pub struct KeyBlock {
    pub unit: f32,
    pub key: f32,
    pub gap: f32,
    pub bar: f32,
    pub step: f32,
    pub height: f32,
}
