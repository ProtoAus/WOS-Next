// SPDX-License-Identifier: GPL-2.0-or-later
//! SDL timestamps and the frame deadline share a nanosecond clock. Advance to
//! each event before applying it: a late release must not cancel earlier ticks.
mod gamepad;
use crate::{console::Console, play::Game, telemetry, video::Event};
pub use gamepad::{Gamepad, Settings, TRIGGERS};
use std::time::{Duration, Instant};

const UNITS: u64 = 1_000_000;
const TICK: u64 = telemetry::STEP.as_nanos() as u64 * UNITS;
const LIMIT_NS: u64 = 250_000_000;
const MAX_EVENTS: usize = 16_384;

// Command ownership is not physical button state: a bind can be absent,
// remapped, or released by gameplay while the same key is still down.
#[derive(PartialEq)]
enum Button {
    Key(i32),
    Named(String),
    Mouse(i32),
    Pad(i32),
}
#[derive(Default)]
struct Presses {
    held: Vec<Button>,
    unfocused: bool,
}
impl Presses {
    fn fresh(&mut self, e: &Event) -> bool {
        let button = match e.kind {
            2 if e.clicks != 0 => return false,
            2 | 3 if e.key == 0 => Button::Named(e.name().to_ascii_lowercase()),
            2 | 3 => Button::Key(e.key),
            6 | 7 => Button::Mouse(e.key),
            12 | 13 => Button::Pad(e.key),
            9 | 10 => {
                self.unfocused = e.kind == 9;
                return false;
            }
            14 | 15 => {
                self.held.retain(|b| !matches!(b, Button::Pad(_)));
                return false;
            }
            _ => return false,
        };
        if matches!(e.kind, 3 | 7 | 13) {
            self.held.retain(|b| *b != button);
            return false;
        }
        if self.held.contains(&button) {
            return false;
        }
        self.held.push(button);
        !self.unfocused
    }
}

pub struct Input {
    pending: Vec<Event>,
    presses: Presses,
    cursor: u64,
    // Fixed point retains sub-nanosecond residue across arbitrary render splits.
    partial: u64,
}

#[derive(Default)]
pub struct Frame {
    pub ticks: u32,
    pub states: u32,
    pub sim_ms: f64,
    pub mouse: [f32; 2],
    /// What the right stick turned, in degrees: right and down.
    pub stick: [f32; 2],
    pub left: Duration,
    pub elapsed: Duration,
    pub cut: Duration,
}

impl Input {
    pub fn new(now: u64) -> Self {
        Self {
            pending: Vec::with_capacity(128),
            presses: Presses::default(),
            cursor: now,
            partial: 0,
        }
    }

    // Leave excess events in SDL's queue. Even a flood may not grow the
    // engine's buffer without bound or silently discard key-up/focus loss.
    pub fn poll(&mut self, mut next: impl FnMut() -> Option<Event>) {
        while self.pending.len() < MAX_EVENTS {
            let Some(e) = next() else { break };
            self.pending.push(e);
        }
    }

    pub fn frame(
        &mut self,
        now: u64,
        c: &mut Console,
        g: &mut Game,
        measured: bool,
        mut step: impl FnMut(&mut Game, &mut Console) -> bool,
    ) -> Frame {
        let mut frame = Frame::default();
        c.pad_device(g.gamepad.style, &g.gamepad.name);
        #[cfg(feature = "rooms")]
        let spectating = c.spectator.is_some();
        #[cfg(not(feature = "rooms"))]
        let spectating = false;
        if c.captured() || spectating {
            g.gamepad.release();
            g.turn_done();
        }
        let end = now.max(self.cursor);
        // Timing and graph rates must observe the same SDL interval that
        // was actually consumed by the scheduler, including event polling.
        frame.elapsed = Duration::from_nanos(end - self.cursor);
        let clipped = self.cursor.max(end.saturating_sub(LIMIT_NS));
        frame.cut = Duration::from_nanos(clipped - self.cursor);
        self.cursor = clipped;
        let mut scale = speed(c);
        // A tick at the exact event time closes the old interval. SDL FIFO
        // order breaks ties; events delivered late never rewind simulation.
        let mut events = self.pending.drain(..).map(Some).chain([None]);
        let sticks = g.gamepad.raw();
        while let Some(event) = events.next() {
            let at = event.as_ref().map_or(end, |e| match e.timestamp {
                0 => end,
                t => t.clamp(self.cursor, end),
            });
            self.partial += (at - self.cursor) * scale;
            self.cursor = at;
            g.record.now = at;
            if self.partial >= TICK {
                let mark = measured.then(Instant::now);
                while self.partial >= TICK {
                    self.partial -= TICK;
                    let before = g.ticks;
                    g.turn_done();
                    if !step(g, c) {
                        g.quit = true;
                        break;
                    }
                    frame.ticks += 1;
                    frame.states += u32::from(g.ticks > before);
                }
                frame.sim_ms += telemetry::since(mark);
            }
            if g.quit {
                break;
            }
            if let Some(mut e) = event {
                #[cfg(feature = "rooms")]
                let trigger = e.kind == 11 && matches!(e.key, 4 | 5);
                #[cfg(feature = "rooms")]
                if trigger
                    && c.combat.is_some()
                    && c.swings
                        .event(&e, c.captured() || self.presses.unfocused, true)
                {
                    // In an arena the triggers are the bat, as the mouse is.
                    g.gamepad.trigger(&e, c.num("joy_trigger"));
                    continue;
                }
                if e.kind == 11 && e.key > 3 {
                    // From here on a trigger is a button like any other.
                    let Some((kind, key)) = g.gamepad.trigger(&e, c.num("joy_trigger")) else {
                        continue;
                    };
                    (e.kind, e.key, e.dx) = (kind, key, 0.);
                }
                // Physical ownership still needs key-up during focus loss.
                let fresh = self.presses.fresh(&e);
                // The device's focus history survives scheduler replacement on
                // a map load. Don't acquire binds or look from background input.
                let background = match e.kind {
                    2..=8 => wosnext::SURF_TRIAL || spectating,
                    // Also heard without focus, unlike keys.
                    12 | 13 => true,
                    _ => false,
                };
                if background && g.gamepad.unfocused {
                    continue;
                }
                // Sample after advancing to this event, not at poll time. The
                // same press still reaches the recording and the normal bind.
                let captured = c.captured();
                let press = fresh && !captured;
                #[cfg(feature = "rooms")]
                if c.combat.is_some()
                    && c.swings
                        .event(&e, captured || self.presses.unfocused, fresh)
                {
                    continue;
                }
                if e.kind != 5 && !captured && !spectating && !g.finder.observing() {
                    g.record_input(&e, c);
                }
                if (9..=15).contains(&e.kind) {
                    // The controller also tracks focus during level loads,
                    // when there is no frame scheduler to observe it.
                    g.gamepad.event(&e, captured || spectating);
                    if matches!(e.kind, 10 | 11) {
                        continue;
                    }
                }
                if press {
                    c.chase.dismiss();
                }
                // A held button says so once. Focus comes back with it down.
                if e.kind == 12 && !fresh {
                    continue;
                }
                if e.kind == 5 && !captured {
                    // Keep looking responsive even on frames without a tick.
                    // Apply each sample once, independently of frame grouping.
                    if e.dx.is_finite() && e.dy.is_finite() {
                        #[cfg(feature = "rooms")]
                        if let Some(controls) = &mut c.spectator {
                            controls.look(e.dx, e.dy);
                            continue;
                        }
                        // An orbit is not player look: neither the mover nor
                        // its recorded mouse stream should receive this sample.
                        if !g.watching() && !g.finder.observing() && c.chase.orbiting() {
                            let settings = crate::play::look_settings(c);
                            c.chase.orbit([e.dx, e.dy], settings);
                            continue;
                        }
                        if !g.finder.observing() {
                            g.record_input(&e, c);
                        }
                        c.dx = e.dx;
                        c.dy = e.dy;
                        g.look(c);
                        frame.mouse[0] += e.dx;
                        frame.mouse[1] += e.dy;
                    }
                } else {
                    c.event(&e);
                    #[cfg(feature = "rooms")]
                    if spectating {
                        // Pausing the tick alone would still allow restart, loads,
                        // noclip or a second viewer to replace the parked player.
                        c.actions.retain(|line| {
                            let (cmd, args) = line.split_once(' ').unwrap_or((line, ""));
                            match cmd {
                                "map" => !args.eq_ignore_ascii_case(&c.level),
                                "quit" | "screenshot" | "perf" | "getpos" | "viewpos" | "spots"
                                | "course" => true,
                                _ => false,
                            }
                        });
                    }
                    g.actions(c);
                    if wosnext::SURF_TRIAL {
                        g.discard_parked_taps(c);
                    }
                    if c.captured() {
                        g.turn_done();
                    }
                    if g.quit {
                        // A map command can precede focus, controller or close
                        // events already polled from SDL in this same frame.
                        if g.change.is_some()
                            && events.flatten().any(|e| while_loading(&mut g.gamepad, &e))
                        {
                            g.change = None;
                        }
                        break;
                    }
                    if c.captured() {
                        g.gamepad.release();
                    }
                    if c.captured() || e.kind == 9 {
                        frame.mouse = [0.; 2];
                    }
                    scale = speed(c);
                }
            }
        }
        c.pad_device(g.gamepad.style, &g.gamepad.name);
        if !g.quit {
            let unfocused = self.presses.unfocused;
            pad_frame(self.cursor, sticks, unfocused, c, g, &mut frame);
        }
        frame.left = Duration::from_nanos(self.partial / UNITS);
        // The strafe meter samples the exact same partial view as the renderer.
        g.render_alpha = frame.left.as_secs_f32() / telemetry::STEP.as_secs_f32();
        frame
    }
}

/// What the sticks do outside the simulation: menus and cameras, in step
/// with the picture instead of the ticks.
fn pad_frame(
    now: u64,
    before: [[f32; 2]; 2],
    unfocused: bool,
    c: &mut Console,
    g: &mut Game,
    frame: &mut Frame,
) {
    let sticks = g.gamepad.raw();
    if sticks == [[0.; 2]; 2] && before == sticks && !c.pad.active {
        return;
    }
    // A long frame must not fling the view.
    let seconds = frame.elapsed.as_secs_f32().min(0.1);
    let menu = c.captured() && !g.watching();
    c.pad_frame(now, seconds, sticks);
    if !c.actions.is_empty() && !g.quit {
        g.actions(c);
    }
    if menu || unfocused || g.quit {
        return;
    }
    #[cfg(feature = "rooms")]
    let spectating = c.spectator.is_some();
    #[cfg(not(feature = "rooms"))]
    let spectating = false;
    let settings = Settings::read(c);
    let turn = if spectating || g.watching() {
        g.gamepad.camera(&settings, seconds)
    } else {
        g.gamepad.look(&settings, seconds)
    };
    if turn == [0.; 2] {
        return;
    }
    #[cfg(feature = "rooms")]
    if spectating {
        // These cameras count in mouse steps.
        let [sensitivity, yaw, pitch] = crate::play::look_settings(c);
        let steps = [
            -turn[0] / (sensitivity * yaw),
            turn[1] / (sensitivity * pitch),
        ];
        if let Some(controls) = &mut c.spectator
            && steps.iter().all(|s| s.is_finite())
        {
            controls.look(steps[0], steps[1]);
        }
        return;
    }
    if !g.pad_camera(c, turn) {
        frame.stick = [-turn[0], turn[1]];
    }
}
pub fn while_loading(gamepad: &mut Gamepad, event: &Event) -> bool {
    gamepad.loading_event(event);
    event.kind == 1 || (event.kind == 2 && event.name() == "F10")
}

fn speed(c: &Console) -> u64 {
    #[cfg(feature = "rooms")]
    if c.combat.is_some() {
        return UNITS;
    }
    (c.num("host_timescale").clamp(0.01, 5.) as f64 * UNITS as f64).round() as u64
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[cfg(surf_trial)]
#[path = "../tools/surf-trial/native.rs"]
mod native;
