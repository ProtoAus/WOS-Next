// SPDX-License-Identifier: GPL-2.0-or-later
//! WOS cl_hud.qc / sh_strafe.qc. The bar follows the rendered camera;
//! hud_update latches only the numbers, never the fill or its colour.
use super::*;
use crate::scene::{V, add, dot, scale};
use std::collections::VecDeque;

#[cfg(test)]
mod tests;
const SAMPLES: usize = 192;
const CAP: f32 = 30.; // motion/adapter.c: maxairspeed

#[derive(Clone, Copy)]
struct Settings {
    unit: f32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    size: f32,
    smooth: f32,
    groundhold: f32,
    min_speed: f32,
    strict: bool,
    orient: bool,
    travel: f32,
    curve: f32,
    rates: bool,
    why: bool,
    best: f32,
    update: f32,
    round: f32,
}

fn multiplier(c: &Console, key: &str) -> f32 {
    match c.num(key) {
        n if n > 0. => n,
        _ => 1.,
    }
}
/// The bar's size, and whether text is on above or below it.
pub(super) struct Bar {
    pub unit: f32,
    pub width: f32,
    pub height: f32,
    pub size: f32,
    pub above: bool,
    pub below: bool,
}
impl Bar {
    pub fn new(c: &Console, screen: f32) -> Self {
        // WOS ships at hud_scale 2; Next's hud_scale multiplies the shipped size.
        let unit = 2. * c.num("hud_scale");
        let size = c.num("hud_strafe_size");
        Self {
            unit,
            width: (260. * unit * multiplier(c, "hud_strafe_width")).min(screen),
            height: (6. * unit * multiplier(c, "hud_strafe_height")).max(1.),
            size: (if size < 1. { 10. * unit } else { size }).clamp(14., 28.),
            above: c.on("hud_strafe_rates") || c.on("hud_strafe_why"),
            below: c.on("hud_strafe_best"),
        }
    }
}

impl Settings {
    fn read(c: &Console) -> Self {
        let place = Place::new(c);
        let Bar {
            unit,
            width,
            height,
            size,
            ..
        } = Bar::new(c, place.screen[0]);
        let [x, y] = place.spot(Part::Strafe).at;
        let multiplier = |key| multiplier(c, key);
        let smooth = c.num("hud_strafe_smooth");
        let curve = c.num("hud_strafe_curve");
        Self {
            unit,
            x,
            y,
            width,
            height,
            size,
            smooth: if smooth < 0.02 { 0.2 } else { smooth },
            groundhold: c.num("hud_strafe_groundhold"),
            min_speed: c.num("hud_strafe_minspeed"),
            strict: c.on("hud_strafe_strict"),
            orient: c.on("hud_strafe_orient"),
            travel: multiplier("hud_strafe_sens") / (4. * multiplier("hud_strafe_band")),
            curve: if (0.2..=2.).contains(&curve) {
                curve
            } else {
                1.
            },
            rates: c.on("hud_strafe_rates"),
            why: c.on("hud_strafe_why"),
            best: c.num("hud_strafe_best"),
            update: c.num("hud_update"),
            round: c.num("hud_round"),
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Sample {
    time: f64,
    path: f64,
    net: f64,
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Regime {
    #[default]
    Air,
    Plane,
    Ground,
    Slack,
}

#[derive(Default, PartialEq, Clone, Copy)]
enum Why {
    #[default]
    None,
    Message(&'static str),
    Normal(f32, bool),
}

#[derive(Default, PartialEq, Clone, Copy)]
struct Labels {
    revision: u64,
    colour: Colour,
    actual: f32,
    ideal: Option<f32>,
    why: Why,
    best: Option<f32>,
}

#[derive(Default)]
pub(super) struct State {
    settings: Option<(u64, Settings)>,
    epoch: u64,
    yaw: f32,
    current: Sample,
    history: VecDeque<Sample>,
    pub(super) rate: f32,
    pub(super) left: bool,
    pub(super) ideal: f32,
    regime: Regime,
    ground_since: Option<f64>,
    contact: Option<f64>,
    plane: Option<(f64, V)>,
    plane_best: Option<(PlaneInput, f32)>,
    latch: Option<(u64, f64)>,
    numbers: [f32; 2],
    best: Option<f32>,
    labels: Cached<Labels>,
}

impl State {
    pub(super) fn hide(&mut self) {
        if self.settings.is_some() {
            *self = Self::default();
        }
    }

    fn sample(&mut self, now: f64, yaw: f32, window: f64) -> f32 {
        let dt = (now - self.current.time) as f32;
        if !self.history.is_empty() && dt > 0. {
            let mut delta = (yaw - self.yaw) as f64 % 360.;
            if delta.abs() > 180. {
                delta -= 360f64.copysign(delta);
            }
            self.current.path += delta.abs();
            self.current.net += delta;
        }
        self.yaw = yaw;
        self.current.time = now;
        // Accumulate every frame but space checkpoints by time. Even at 2 kHz
        // the 192 slots cover the whole window, not just the last 96 ms.
        if self
            .history
            .back()
            .is_none_or(|s| now - s.time >= window / (SAMPLES - 1) as f64)
        {
            if self.history.len() == SAMPLES {
                self.history.pop_front();
            }
            self.history.push_back(self.current);
        }
        let index = self
            .history
            .partition_point(|s| now - s.time >= window)
            .saturating_sub(1);
        let old = self.history[index];
        let span = now - old.time;
        if span > 0.0001 {
            self.rate = ((self.current.path - old.path) / span) as f32;
            let net = ((self.current.net - old.net) / span) as f32;
            if self.rate > 5. && net.abs() > self.rate * 0.75 {
                self.left = net > 0.;
            }
        }
        dt
    }

    fn ramp(&mut self, g: &Game, orient: bool) -> (bool, Option<V>, bool) {
        let now = self.current.time;
        if g.player.boarding != 0 {
            self.contact = Some(now);
        }
        let riding = self.contact.is_some_and(|last| now - last <= 0.08);
        let mut flipped = false;
        if riding && let Some(mut n) = g.ramp_normal().or_else(|| g.board_normal()) {
            flipped = if orient {
                n[2] < 0.
            } else {
                dot(g.player.vel, n) > 0.
            };
            if flipped {
                n = scale(n, -1.);
            }
            self.plane = Some((now, n));
        }
        // Contact bridges short gaps; a usable plane outlives contact. Only
        // contact, not a held plane by itself, can suppress the flat fallback.
        let n = self.plane.filter(|(t, _)| now - t <= 0.25).map(|(_, n)| n);
        (riding, n, flipped)
    }

    fn target(&mut self, c: &Console, g: &Game, s: Settings, latch: bool) -> (f32, f32, Why) {
        let cmd = g.cmd;
        let tick = cmd.dt;
        let p = g.player;
        let speed = p.speed();
        let now = self.current.time;
        let ground = if p.grounded != 0 {
            (now - *self.ground_since.get_or_insert(now)) as f32 >= s.groundhold
        } else {
            self.ground_since = None;
            false
        };
        let wish = if p.ducked != 0 && (ground || cmd.version >= 24) {
            cmd.maxspeed * 0.34 // motion/adapter.c: duckspeed
        } else {
            cmd.maxspeed
        };
        let need_best = s.best != 0. && (latch || self.best.is_none());
        if ground {
            self.regime = Regime::Ground;
            let accel = if cmd.accelerate > 0. {
                cmd.accelerate
            } else {
                5.
            };
            let gain = accel * tick * wish;
            let vf = (speed - speed.max(cmd.stopspeed) * cmd.friction * tick).max(0.);
            let cos = if vf < 1. {
                1.
            } else {
                ((wish - gain) / vf).clamp(-1., 1.)
            };
            if need_best {
                self.best = Some((vf * vf + 2. * gain * (cos * vf) + gain * gain).sqrt() - speed);
            }
            let ideal = (gain * (1. - cos * cos).sqrt())
                .atan2(vf + gain * cos)
                .to_degrees()
                / tick;
            return (if ideal <= 10. { 0. } else { ideal }, 1., Why::None);
        }

        // Surf 24 classifies deadstrafe before the second half-gravity step.
        let gravity = cmd.gravity * tick;
        let z = p.vel[2] + if cmd.version >= 24 { gravity * 0.5 } else { 0. };
        let friction = if z > 0. && z <= 140. { 0.25 } else { 1. };
        if cmd.airaccelerate * cmd.maxspeed * tick * friction < CAP {
            self.regime = Regime::Slack;
            self.best = None;
            return (0., 1., Why::Message("air cap does not bind"));
        }
        let rate = cmd.airaccelerate * wish * tick * friction;
        let gain = rate.min(CAP);
        let (riding, normal, flipped) = self.ramp(g, s.orient);
        let mut factor = 1.;
        let mut why = Why::None;
        let speed1 = speed.max(1.);
        let mut ideal;
        self.regime = Regime::Air;
        if let Some(n) = normal
            && (0.05..=0.7).contains(&n[2])
            && let Some(wn) = wish_dot(g.strafe_input(c), self.yaw, n)
        {
            self.regime = Regime::Plane;
            let denom = 1. - wn * wn;
            let along = gravity * n[2] * wn;
            let rotation = gain * denom + along;
            ideal = rotation.max(0.).atan2(speed1).to_degrees() / tick;
            if ideal > 0.001 && denom >= 0.05 {
                factor = (CAP + along / denom).clamp(CAP * 0.5, CAP * 4.) / CAP;
            }
            if need_best {
                // The optimum is independent of camera and wish heading. Never
                // repeat the 98 trials for an unchanged movement observation.
                let input = PlaneInput {
                    v: p.vel,
                    n,
                    gravity,
                    rate,
                };
                if self.plane_best.is_none_or(|(old, _)| old != input) {
                    self.plane_best = Some((input, plane_best(input)));
                }
                self.best = self.plane_best.map(|(_, best)| best);
            }
        } else if s.strict && riding {
            ideal = 0.;
            self.best = None;
            if s.why {
                why = match normal {
                    None => Why::Message("ramp: no plane"),
                    Some(n) if !(0.05..=0.7).contains(&n[2]) => Why::Normal(n[2], flipped),
                    _ if c.down("+moveleft") && c.down("+moveright") => {
                        Why::Message("strafe keys cancel")
                    }
                    _ if c.down("+left") || c.down("+right") => {
                        Why::Message("turn keys do not strafe")
                    }
                    _ => Why::Message("no strafe key held"),
                };
            }
        } else {
            ideal = gain.atan2(speed1).to_degrees() / tick;
            if need_best {
                self.best = Some((speed1 * speed1 + gain * gain).sqrt() - speed1);
            }
        }
        if speed < s.min_speed {
            ideal = 0.;
            why = Why::Message("too slow to grade");
        }
        (ideal, factor, why)
    }
}

fn wish_dot([forward, side]: [f32; 2], yaw: f32, n: V) -> Option<f32> {
    let len = (forward * forward + side * side).sqrt();
    if len < 0.001 {
        return None;
    }
    let (sin, cos) = yaw.to_radians().sin_cos();
    let wish = [
        (cos * forward + sin * side) / len,
        (sin * forward - cos * side) / len,
        0.,
    ];
    Some(dot(wish, n).clamp(-1., 1.))
}

#[derive(Clone, Copy, PartialEq)]
struct PlaneInput {
    v: V,
    n: V,
    gravity: f32,
    rate: f32,
}

// Strafe_PlaneBest: horizontal wishes only. Project gravity into the plane
// first; test raw acceleration against each heading's remaining cap.
fn plane_best(
    PlaneInput {
        v,
        n,
        gravity,
        rate,
    }: PlaneInput,
) -> f32 {
    let speed = dot(v, v).sqrt();
    if speed < 1. {
        return 0.;
    }
    let pz = add([0., 0., 1.], scale(n, -n[2]));
    let u = add(v, scale(pz, -gravity));
    let baseline = dot(u, u);
    let mut best = baseline;
    let mut mid = 0.;
    let mut step = std::f32::consts::TAU / 72.;
    for round in 0..3 {
        let (start, count) = if round == 0 {
            (0., 72)
        } else {
            let start = mid - step;
            step = 2. * step / 12.;
            (start, 13)
        };
        for i in 0..count {
            let angle = start + i as f32 * step;
            let (sin, cos) = angle.sin_cos();
            let w = [cos, sin, 0.];
            let a = (CAP - dot(v, w)).min(rate);
            if a > 0. {
                let wn = dot(w, n);
                let trial = baseline + 2. * a * dot(u, w) + a * a * (1. - wn * wn);
                if trial > best {
                    best = trial;
                    mid = angle;
                }
            }
        }
    }
    best.sqrt() - speed
}

fn quality_colour(q: f32) -> Colour {
    if q < 0. {
        [0.65, 0.65, 0.65, 1.]
    } else if q > 0.96 {
        [0.30, 1., 0.45, 1.]
    } else if q > 0.85 {
        [0.70, 0.95, 0.35, 1.]
    } else if q > 0.65 {
        [1., 0.85, 0.25, 1.]
    } else if q > 0.40 {
        [1., 0.55, 0.20, 1.]
    } else {
        [1., 0.30, 0.30, 1.]
    }
}

impl Ui {
    pub(super) fn strafe(&mut self, c: &Console, g: &Game) {
        let state = &mut self.strafe;
        if g.noclip || !c.on("hud_strafe") {
            state.hide();
            return;
        }
        let now = (g.ticks as f64 + g.render_alpha as f64) * g.cmd.dt as f64;
        if g.strafe_epoch != state.epoch || now < state.current.time {
            state.hide();
            state.epoch = g.strafe_epoch;
        }
        let s = match state.settings {
            Some((rev, settings)) if rev == c.hud_revision => settings,
            _ => {
                let settings = Settings::read(c);
                state.settings = Some((c.hud_revision, settings));
                state.latch = None;
                state.best = None;
                settings
            }
        };
        let dt = state.sample(now, g.render_yaw(c, g.render_alpha), s.smooth as f64);
        let latch = (s.rates || s.best != 0.)
            && state.latch.is_none_or(|(tick, last)| {
                s.update == 0.
                    || (s.update < 0. && g.ticks != tick)
                    || (s.update > 0. && now - last >= 1. / s.update as f64)
                    || now - last >= 0.25
            });
        let previous = state.regime;
        let (want, factor, why) = state.target(c, g, s, latch);
        if previous != state.regime || want <= 0.001 || state.ideal <= 0.001 || dt <= 0. {
            state.ideal = want;
        } else {
            state.ideal += (want - state.ideal) * (dt / s.smooth).min(1.);
        }
        if latch {
            state.latch = Some((g.ticks, now));
            state.numbers = [state.rate, state.ideal];
        }
        let graded = state.ideal > 0.001;
        let error = if graded {
            (state.rate / state.ideal - 1.) * factor
        } else {
            0.
        };
        let quality = if graded {
            (1. - error * error).max(0.)
        } else {
            -1.
        };
        let colour = quality_colour(quality);
        let left = state.left;
        let labels = Labels {
            revision: c.hud_revision,
            colour,
            actual: state.numbers[0],
            ideal: graded.then_some(state.numbers[1]),
            why: if s.why { why } else { Why::None },
            best: state.best,
        };
        let x = s.x - 0.5 * s.width;
        self.rect(
            x,
            s.y,
            s.width,
            s.height,
            0.,
            [0.05, 0.06, 0.08, 0.61 * self.hud_bg_alpha],
        );
        if graded {
            let mut frac = (error * s.travel).clamp(-1., 1.);
            if s.curve != 1. {
                frac = frac.abs().powf(s.curve).copysign(frac);
            }
            let fill = s.width * (0.5 + 0.5 * frac);
            let start = if left { x + s.width - fill } else { x };
            self.rect(start, s.y, fill, s.height, 0., alpha(colour, 0.85));
        }
        self.rect(
            s.x - s.unit * 0.5,
            s.y - 2. * s.unit,
            s.unit,
            s.height + 4. * s.unit,
            0.,
            [1., 1., 1., 0.9],
        );
        if s.rates || labels.why != Why::None || labels.best.is_some() {
            self.cached(
                |ui| &mut ui.strafe.labels,
                labels,
                |ui| ui.strafe_labels(s, labels),
            );
        }
    }

    fn strafe_labels(&mut self, s: Settings, labels: Labels) {
        let round = |v: f32| {
            if s.round == 0. {
                v
            } else {
                (v / s.round + 0.5).floor() * s.round
            }
        };
        let px = s.size;
        let baseline = s.y - 15. * s.unit + px * 0.8;
        let gap = 8. * s.unit;
        if s.rates {
            let actual = format!("{:.0}/s", round(labels.actual));
            self.mono(
                [s.x - gap, baseline],
                px,
                alpha(labels.colour, 0.95),
                &actual,
                true,
            );
            if let Some(ideal) = labels.ideal {
                self.mono(
                    [s.x + gap, baseline],
                    px,
                    [0.45, 0.70, 1., 0.95],
                    &format!("{:.0}/s", round(ideal)),
                    false,
                );
            }
        }
        if labels.why != Why::None {
            let normal;
            let reason: &str = match labels.why {
                Why::Normal(nz, flipped) => {
                    let msg = if flipped { "flipped" } else { "out of band" };
                    normal = format!("ramp: nz {nz:.2} {msg}");
                    &normal
                }
                Why::Message(msg) => msg,
                Why::None => "",
            };
            let small = (px * 0.7).max(12.);
            self.mono(
                [s.x + gap, s.y - 14. * s.unit + 0.8 * small],
                small,
                [0.74, 0.74, 0.74, 0.95],
                reason,
                false,
            );
        }
        if let Some(best) = labels.best {
            let col = if best >= 0. {
                [0.48, 0.93, 0.48, 0.75]
            } else {
                [0.70, 0.70, 0.72, 0.75]
            };
            let label = if s.best >= 2. {
                " u/s per tick at best"
            } else {
                " u/s/tick"
            };
            let number = if s.round >= 1. {
                format!("{:+.0}", round(best))
            } else {
                format!("{best:+.1}")
            };
            let y = s.y + s.height + 4. * s.unit + 0.8 * px;
            self.title([s.x, y], px, col, &format!("{number}{label}"), true);
        }
    }
}
