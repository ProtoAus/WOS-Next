// SPDX-License-Identifier: GPL-2.0-or-later
//! Sticks and triggers. Buttons are ordinary binds (`pad_a`, `pad_lb`, ...) and
//! go through the console like keys; only what has no key equivalent is here.
use crate::{
    console::{Console, pad::Style},
    video::Event,
};
use wosnext::simulation::Player;

unsafe extern "C" {
    fn gpu_gamepad_init() -> i32;
}

/// The two triggers as buttons, after SDL's own.
pub const TRIGGERS: [i32; 2] = [32, 33];
/// What counts as let go after a menu, whatever the dead zone is.
const NEUTRAL: f32 = 0.25;

/// The player's controller settings, read once per tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub dead: [f32; 2],
    pub curve: f32,
    /// Degrees per second at full deflection.
    pub look: [f32; 2],
    /// Strafing like a D-pad in the air.
    pub air: bool,
    pub side: f32,
    /// Half the width of the brake zone at the bottom, in degrees.
    pub brake: f32,
}
impl Settings {
    pub fn read(c: &Console) -> Self {
        let pitch = c.num("joy_pitch") * if c.on("joy_inverty") { -1. } else { 1. };
        Self {
            dead: [c.num("joy_deadzone_move"), c.num("joy_deadzone_look")],
            curve: c.num("joy_curve"),
            look: [c.num("joy_yaw"), pitch],
            air: c.on("joy_airstrafe"),
            side: c.num("joy_air_side"),
            brake: c.num("joy_air_back") * 0.5,
        }
    }
}

#[derive(Default)]
struct Stick {
    raw: [f32; 2],
    blocked: bool,
}
impl Stick {
    fn axis(&mut self, axis: usize, sample: f32, captured: bool) {
        self.raw[axis] = sample / if sample < 0. { 32768. } else { 32767. };
        // A stick held across a menu/focus change must return to neutral
        // before small changes on either axis can start movement again.
        let held = self.raw[0].hypot(self.raw[1]) > NEUTRAL;
        self.blocked = held && (self.blocked || captured);
    }
    fn free(&self) -> [f32; 2] {
        if self.blocked { [0.; 2] } else { self.raw }
    }
    /// Radial, so the dead zone never pulls a push towards an axis. Many sticks
    /// stop short of their corners: full is a little before the end.
    fn value(&self, dead: f32, curve: f32) -> [f32; 2] {
        const FULL: f32 = 0.96;
        let [x, y] = self.free();
        let radius = x.hypot(y);
        if radius <= dead {
            return [0.; 2];
        }
        let amount = ((radius.min(FULL) - dead) / (FULL - dead)).powf(curve);
        [x / radius * amount, y / radius * amount]
    }
    fn release(&mut self) {
        self.blocked |= self.raw[0].hypot(self.raw[1]) > NEUTRAL;
    }
}

/// Whether the player flies. Not the same as "not on the ground": a step down
/// is not a jump, a bhop's landing is not a stop, and swimming or climbing
/// needs the whole stick.
#[derive(Default)]
struct Flight {
    flying: bool,
    afloat: bool,
    ground: u8,
    air: u8,
    still: u8,
    falling: u8,
}
impl Flight {
    /// Ticks of 15 ms.
    const LANDED: u8 = 6;
    const LEFT: u8 = 4;
    const SURE: u8 = 3;

    /// `fall`: what gravity takes from the vertical speed in one tick.
    fn tick(&mut self, p: &Player, before: &Player, fall: f32) -> bool {
        if p.grounded != 0 {
            (self.air, self.still, self.falling) = (0, 0, 0);
            self.afloat = false;
            self.ground = self.ground.saturating_add(1);
            self.flying &= self.ground < Self::LANDED;
            return self.flying;
        }
        self.ground = 0;
        self.air = self.air.saturating_add(1);
        // Gravity shows in the speed. On a ladder and in water it does not, and
        // nobody is fast there.
        let gained = p.vel[2] - before.vel[2];
        let ramp = p.boarding != 0;
        let slow = p.speed() < 400. && p.vel[2].abs() < 400.;
        let count = |n: u8, on: bool| if on { n.saturating_add(1) } else { 0 };
        let level = !ramp && slow && before.grounded == 0 && gained.abs() < 0.25 * fall;
        self.still = count(self.still, level);
        self.falling = count(self.falling, (gained + fall).abs() < 0.4 * fall);
        if self.still >= Self::SURE {
            self.afloat = true;
        } else if ramp || self.falling >= Self::SURE {
            self.afloat = false;
        }
        let jumped = before.grounded != 0 && p.vel[2] > 100.;
        self.flying |= jumped || ramp || self.air >= Self::LEFT;
        self.flying &= !self.afloat;
        self.flying
    }
}

/// The stick as a D-pad. Left and right are all or nothing however crooked the
/// push is, forward does nothing, and only a push into the middle of the bottom
/// brakes.
#[derive(Default)]
struct Air {
    side: i8,
    brake: bool,
    rolled: u8,
}
impl Air {
    /// Rolling along the bottom from one side to the other is no brake.
    const ROLL: u8 = 4;

    /// Right and back, each -1, 0 or 1.
    fn tick(&mut self, [x, y]: [f32; 2], s: &Settings) -> [f32; 2] {
        // A little wider once it is on, so that a thumb on the edge of the zone
        // does not flicker between braking and strafing.
        let width = s.brake + if self.brake { 6. } else { 0. };
        let reach = if self.brake { 0.35 } else { 0.5 };
        let middle = s.brake > 0. && x.hypot(y) >= reach && x.abs().atan2(y).to_degrees() <= width;
        if middle {
            self.rolled = self.rolled.saturating_add(1);
            if self.side == 0 || self.rolled > Self::ROLL {
                self.brake = true;
                self.side = 0;
            }
        } else {
            self.rolled = 0;
            self.brake = false;
            let dir = if x < 0. { -1 } else { 1 };
            if x.abs() >= s.side {
                self.side = dir;
            } else if x.abs() < 0.6 * s.side || dir != self.side {
                self.side = 0;
            }
        }
        [f32::from(self.side), f32::from(u8::from(self.brake))]
    }
}

#[derive(Default)]
pub struct Gamepad {
    sticks: [Stick; 2],
    triggers: [bool; 2],
    flight: Flight,
    air: Air,
    /// What the last command moved: forward, back, left, right.
    shown: [bool; 4],
    /// Yaw and pitch of the last tick, which the picture has yet to catch up on.
    turned: [f32; 2],
    /// Which one it is. Also known while a map loads, when nobody else listens.
    pub style: Option<Style>,
    pub name: String,
    pub(super) unfocused: bool,
}

impl Gamepad {
    pub fn init() -> bool {
        // Called only by the interactive main thread after Video::new.
        unsafe { gpu_gamepad_init() != 0 }
    }
    /// Where the sticks are, for the menus.
    pub fn raw(&self) -> [[f32; 2]; 2] {
        [self.sticks[0].raw, self.sticks[1].raw]
    }
    /// Degrees of yaw (left is positive) and pitch for this long.
    pub fn look(&self, s: &Settings, seconds: f32) -> [f32; 2] {
        let [x, y] = self.sticks[1].value(s.dead[1], s.curve);
        [-x * s.look[0] * seconds, y * s.look[1] * seconds]
    }
    /// The same for a camera. Its window has the buttons, so there is no game
    /// that a held stick could disturb.
    pub fn camera(&self, s: &Settings, seconds: f32) -> [f32; 2] {
        let free = Stick {
            raw: self.sticks[1].raw,
            blocked: false,
        };
        let [x, y] = free.value(s.dead[1], s.curve);
        [-x * s.look[0] * seconds, y * s.look[1] * seconds]
    }
    pub fn turned(&mut self, by: [f32; 2]) {
        self.turned = by;
    }
    pub fn behind(&self) -> [f32; 2] {
        self.turned
    }
    /// Right and back, from -1 to 1. Once per tick, before the move.
    pub fn movement(
        &mut self,
        s: &Settings,
        p: &Player,
        before: &Player,
        fall: f32,
        free: bool,
    ) -> [f32; 2] {
        let flying = self.flight.tick(p, before, fall) && !free && s.air;
        let stick = self.sticks[0].free();
        let [side, back] = if !flying {
            self.air = Air::default();
            self.sticks[0].value(s.dead[0], 1.)
        } else {
            let [x, y] = stick;
            // Nearly at a standstill there is nothing to lose: forward gets you
            // over the edge you jumped at.
            if p.speed() < 60. && -y > x.abs().max(0.5) {
                self.air = Air::default();
                [0., -1.]
            } else {
                self.air.tick(stick, s)
            }
        };
        const SEEN: f32 = 0.35;
        self.shown = [back < -SEEN, back > SEEN, side < -SEEN, side > SEEN];
        [side, back]
    }
    /// For the key display.
    pub fn shows(&self, key: &str) -> bool {
        ["+forward", "+back", "+moveleft", "+moveright"]
            .iter()
            .position(|k| *k == key)
            .is_some_and(|i| self.shown[i])
    }
    /// A trigger that crossed its point, as a button. It has to come well back
    /// before it counts again.
    pub(super) fn trigger(&mut self, e: &Event, point: f32) -> Option<(i32, i32)> {
        let i = usize::try_from(e.key - 4).ok().filter(|&i| i < 2)?;
        let at = e.dx / 32767.;
        let down = at >= if self.triggers[i] { point * 0.7 } else { point };
        (std::mem::replace(&mut self.triggers[i], down) != down)
            .then_some((if down { 12 } else { 13 }, TRIGGERS[i]))
    }

    pub(crate) fn release(&mut self) {
        for stick in &mut self.sticks {
            stick.release();
        }
        self.air = Air::default();
        self.shown = [false; 4];
        self.turned = [0.; 2];
    }

    pub(crate) fn loading_event(&mut self, e: &Event) {
        self.trigger_while_loading(e);
        self.event(e, true);
    }
    fn trigger_while_loading(&mut self, e: &Event) {
        if e.kind == 11 {
            self.trigger(e, 0.35);
        }
    }

    pub(super) fn event(&mut self, e: &Event, captured: bool) {
        let blocked = captured || self.unfocused;
        let key = e.key as usize;
        match e.kind {
            9 => {
                self.unfocused = true;
                self.release();
            }
            10 => self.unfocused = false,
            11 if key < 4 && (-32768.0..=32767.0).contains(&e.dx) => {
                self.sticks[key / 2].axis(key % 2, e.dx, blocked);
            }
            14 | 15 => {
                self.sticks = Default::default();
                self.triggers = [false; 2];
                self.release();
                self.style = (e.kind == 15).then(|| Style::new(e.key));
                self.name = if e.kind == 15 {
                    e.name()
                } else {
                    String::new()
                };
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
