// SPDX-License-Identifier: GPL-2.0-or-later
//! In-memory, map-local rewind and exact saves. No file format or external
//! snapshot input: saves.rs keeps a pose on disk, never this state. The ring
//! is reserved while loading; a live tick only overwrites one slot.
use super::{Board, Cmd, Game, Player, V, record::Mark};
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
#[derive(Clone, Copy)]
pub(super) struct Local {
    cmd: Cmd,
    ticks: u64,
    noclip: bool,
    attempt: Option<Attempt>,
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
