// SPDX-License-Identifier: GPL-2.0-or-later
//! In-memory, map-local rewind and exact saves. No file format or external
//! snapshot input: saves.rs keeps a pose on disk, never this state. The ring
//! is reserved while loading; a live tick only overwrites one slot.
use super::{
    Board, Cmd, Game, Player, V,
    record::{
        Mark,
        snap::{HIGH, Words},
    },
};
use crate::{
    course::{Attempt, Kind},
    pack::Result,
    telemetry::STEP,
};
use std::{ffi::c_void, ptr::NonNull};

const CAPACITY: usize = 10_000_u128.div_ceil(STEP.as_millis()) as usize;

unsafe extern "C" {
    fn motion_save(player: *const Player) -> *mut c_void;
    fn motion_capture(slot: *mut c_void, player: *const Player) -> i32;
    fn motion_load(player: *mut Player, slot: *const c_void) -> i32;
    fn motion_forget(slot: *mut c_void);
}

// The opaque mover slot owns Player, precision-sensitive mover state, pending
// trigger events and contacts. This half owns Rust's tick-relative state. No
// immutable course geometry, input devices, user settings or wall clock.
#[derive(Clone, Copy, Default)]
pub(super) struct Local {
    pub(super) cmd: Cmd,
    pub(super) ticks: u64,
    noclip: bool,
    pub(super) attempt: Option<Attempt>,
    free_jumped: bool,
    board: Option<Board>,
    jump_z: Option<f32>,
    anchor: super::Anchor,
    leave: Option<(f32, f32, Option<f32>, Option<f32>)>,
    last_contact: Option<u64>,
    valid_ride: bool,
    ramp: V,
}

impl Local {
    pub(super) fn from_game(g: &Game) -> Self {
        Self {
            cmd: g.cmd,
            ticks: g.ticks,
            noclip: g.noclip,
            attempt: g.course.as_ref().map(|course| course.attempt()),
            free_jumped: g.free_jumped,
            board: g.board,
            jump_z: g.jump_z,
            anchor: g.anchor,
            leave: g.leave,
            last_contact: g.last_contact,
            valid_ride: g.valid_ride,
            ramp: g.ramp,
        }
    }

    /// The same, had the clock of ticks begun with a recording.
    pub(super) fn counted(mut self, ticks: u64) -> Self {
        let was = std::mem::replace(&mut self.ticks, ticks);
        let dt = self.cmd.dt;
        // Times of the HUD are ticks as well.
        let time = |t: &mut f32| {
            let ago = was as i64 - (*t / dt).round() as i64;
            *t = (ticks as i64 - ago) as f32 * dt;
        };
        let tick = |t: &mut u64| *t = (*t + ticks).saturating_sub(was);
        self.board.iter_mut().for_each(|b| time(&mut b.at));
        self.leave.iter_mut().for_each(|l| time(&mut l.0));
        self.last_contact.iter_mut().for_each(tick);
        let settling = self.anchor.settling.iter_mut();
        settling.flat_map(|(_, first)| first).for_each(tick);
        self
    }

    /// For a snapshot in a recording: what a course has, but for its timer.
    pub(super) fn words(&mut self, w: &mut impl Words) -> Option<()> {
        let c = &mut self.cmd;
        c.version = 24;
        for x in [
            &mut c.dt,
            &mut c.forward,
            &mut c.side,
            &mut c.up,
            &mut c.gravity,
            &mut c.airaccelerate,
            &mut c.accelerate,
            &mut c.friction,
            &mut c.stopspeed,
            &mut c.maxspeed,
            &mut c.maxvelocity,
            &mut c.noclipspeed,
        ] {
            w.float(x, HIGH)?;
        }
        w.word(&mut c.jump)?;
        w.word(&mut c.duck)?;
        w.word(&mut c.walk)?;
        if w.some(&mut self.board)?
            && let Some(b) = &mut self.board
        {
            w.word(&mut b.grade)?;
            for x in [
                &mut b.at,
                &mut b.kept,
                &mut b.loss,
                &mut b.cost,
                &mut b.angle,
                &mut b.horizontal,
                &mut b.absolute_energy,
            ] {
                w.float(x, HIGH)?;
            }
            w.maybe(&mut b.energy, HIGH)?;
        }
        w.maybe(&mut self.jump_z, HIGH)?;
        w.maybe(&mut self.anchor.floor, HIGH)?;
        if w.some(&mut self.anchor.settling)?
            && let Some((z, first)) = &mut self.anchor.settling
        {
            w.float(z, HIGH)?;
            if w.some(first)? {
                w.word(first.as_mut()?)?;
            }
        }
        if w.some(&mut self.leave)?
            && let Some((at, speed, energy, level)) = &mut self.leave
        {
            w.float(at, HIGH)?;
            w.float(speed, HIGH)?;
            w.maybe(energy, HIGH)?;
            w.maybe(level, HIGH)?;
        }
        if w.some(&mut self.last_contact)? {
            w.word(self.last_contact.as_mut()?)?;
        }
        w.word(&mut self.valid_ride)?;
        w.floats(&mut self.ramp, HIGH)
    }

    /// `kind`: what a run can still be worth from here.
    pub(super) fn restore(self, g: &mut Game, kind: Kind) {
        g.prev = g.player; // never interpolate across a placement
        self.apply(g);
        g.hud_revision = g.hud_revision.wrapping_add(1);
        if let Some(course) = &mut g.course {
            course.at_best(kind);
            course.write_label(&mut g.course_label);
        }
        g.reset_strafe();
    }

    /// The values alone, for one moment among many of a replay.
    pub(super) fn apply(&self, g: &mut Game) {
        g.cmd = self.cmd;
        g.ticks = self.ticks;
        g.free_jumped = self.free_jumped;
        g.noclip = self.noclip;
        if let (Some(course), Some(attempt)) = (&mut g.course, self.attempt) {
            course.restore(attempt);
        }
        g.board = self.board;
        g.jump_z = self.jump_z;
        g.anchor = self.anchor;
        g.leave = self.leave;
        g.last_contact = self.last_contact;
        g.valid_ride = self.valid_ride;
        g.ramp = self.ramp;
    }
}

pub(super) struct Slot {
    native: NonNull<c_void>,
    local: Option<Local>,
}

impl Slot {
    pub(super) fn reserve(player: &Player) -> Result<Self> {
        let native = NonNull::new(unsafe { motion_save(player) })
            .ok_or("could not reserve practice history")?;
        Ok(Self {
            native,
            local: None,
        })
    }

    pub(super) fn capture(&mut self, player: &Player, local: Local) -> bool {
        // SAFETY: this slot owns a live native allocation; the bridge also
        // checks the map generation before copying either half of the state.
        let ok = unsafe { motion_capture(self.native.as_ptr(), player) } != 0;
        self.local = ok.then_some(local);
        ok
    }

    pub(super) fn load(&self, player: &mut Player) -> Result<Local> {
        let local = self.local.ok_or("empty practice slot")?;
        if unsafe { motion_load(player, self.native.as_ptr()) } == 0 {
            return Err("expired practice snapshot".into());
        }
        Ok(local)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        // Slots do not borrow the map allocation and may outlive shutdown.
        unsafe { motion_forget(self.native.as_ptr()) }
    }
}

pub(super) struct History {
    slots: Vec<Slot>,
    // Where the recording was at each of them.
    marks: Vec<Option<Mark>>,
    next: usize,
    available: usize,
}

impl Game {
    pub fn try_history(&mut self, c: &mut super::Console) {
        if let Err(err) = self.enable_history() {
            c.log(&format!("Rewind unavailable: {err}"));
        }
    }

    pub fn enable_history(&mut self) -> Result<()> {
        let mut slots = Vec::new();
        slots.try_reserve_exact(CAPACITY)?;
        for _ in 0..CAPACITY {
            slots.push(Slot::reserve(&self.player)?);
        }
        self.history = Some(History {
            marks: vec![None; slots.len()],
            slots,
            next: 0,
            available: 0,
        });
        Ok(())
    }

    pub(super) fn clear_rewind(&mut self) {
        if let Some(h) = &mut self.history {
            h.available = 0;
        }
    }

    pub(super) fn record_boundary(&mut self) {
        let local = Local::from_game(self);
        if let Some(h) = &mut self.history {
            if h.slots[h.next].capture(&self.player, local) {
                h.marks[h.next] = self.record.mark();
                h.next = (h.next + 1) % CAPACITY;
                h.available = (h.available + 1).min(CAPACITY);
            } else {
                h.available = 0;
            }
        }
    }

    pub(super) fn rewind(&mut self, args: &str) -> Result<String> {
        let h = self.history.as_mut().ok_or("rewind needs a course map")?;
        let seconds = if args.is_empty() {
            3.
        } else {
            args.parse::<f64>().unwrap_or(0.)
        };
        if !(seconds > 0. && seconds <= 10.) {
            return Err("rewind expects seconds in (0, 10]".into());
        }
        if h.available == 0 {
            return Err("no practice history yet".into());
        }
        let count = ((seconds / STEP.as_secs_f64()).round() as usize).clamp(1, h.available);
        let index = (h.next + CAPACITY - count) % CAPACITY;
        let saved = h.slots[index].load(&mut self.player)?;
        let mark = h.marks[index];
        // Discard the abandoned future but preserve older history.
        h.next = index;
        h.available -= count;
        saved.restore(self, Kind::Segmented);
        self.line_rewound(count as u32);
        self.record.rewound(mark);
        self.record_resumed();
        Ok(format!(
            "Rewound {:.3} s",
            count as f64 * STEP.as_secs_f64()
        ))
    }
}
