// SPDX-License-Identifier: GPL-2.0-or-later
//! Local simulation rates, not packet rates. Publish before drawing the frame
//! containing a completed tick. Keep graph history in 100 ms wall-time bins;
//! neither render FPS nor the configured tick rate is an observation.
use super::{COLS, Duration, Frame, STEP};

const BIN: Duration = Duration::from_millis(100);

#[derive(Default, Clone, Copy)]
pub struct Column {
    pub commands: u32,
    pub states: u32,
    peak: u32,
    cut: Duration,
    elapsed: Duration,
}

pub struct TickGraph {
    bins: [Column; COLS],
    head: usize,
    time: Duration,
    pending: Duration,
    pending_cut: Duration,
    pub revision: u64,
    pub columns: u64,
    pub step: Duration,
    pub phase_ms: f32,
    pub out_hz: f32,
    pub in_hz: f32,
    pub peak: u32,
    pub cut_ms: f32,
}

impl Default for TickGraph {
    fn default() -> Self {
        Self {
            bins: [Column::default(); COLS],
            head: 0,
            time: Duration::ZERO,
            pending: Duration::ZERO,
            pending_cut: Duration::ZERO,
            revision: 0,
            columns: 0,
            step: STEP,
            phase_ms: 0.,
            out_hz: 0.,
            in_hz: 0.,
            peak: 0,
            cut_ms: 0.,
        }
    }
}

impl TickGraph {
    pub fn history(&self) -> impl DoubleEndedIterator<Item = &Column> {
        self.bins[self.head + 1..]
            .iter()
            .chain(&self.bins[..=self.head])
    }
    pub fn current(&self) -> &Column {
        &self.bins[self.head]
    }

    pub(super) fn reset(&mut self) {
        // Keep generation numbers monotone across disable -> re-enable,
        // even when no panel was drawn during the disabled interval.
        *self = Self {
            revision: self.revision.wrapping_add(1),
            columns: self.columns.wrapping_add(1),
            ..Self::default()
        };
    }

    pub(super) fn observe(&mut self, frame: &Frame, step: Duration) {
        self.pending += frame.elapsed;
        self.pending_cut += frame.cut;
        let (commands, states) = (frame.ticks, frame.states);
        if commands == 0 && states == 0 {
            return;
        }
        let elapsed = std::mem::take(&mut self.pending);
        self.time += elapsed;
        if self.time >= BIN {
            let advance = (self.time.as_nanos() / BIN.as_nanos()).min(COLS as u128);
            self.time = Duration::from_nanos((self.time.as_nanos() % BIN.as_nanos()) as u64);
            for _ in 0..advance {
                self.head = (self.head + 1) % COLS;
                self.bins[self.head] = Column::default();
            }
            self.columns = self.columns.wrapping_add(1);
        }
        let col = &mut self.bins[self.head];
        col.elapsed += elapsed;
        col.commands += commands;
        col.states += states;
        col.peak = col.peak.max(states);
        // Clamp applies to the individual input frame, not idle render time
        // accumulated while waiting for a tick (e.g. slow motion).
        col.cut += std::mem::take(&mut self.pending_cut);
        let mut recent = Column::default();
        for b in self.history().rev() {
            recent.elapsed += b.elapsed;
            recent.commands += b.commands;
            recent.states += b.states;
            recent.cut += b.cut;
            recent.peak = recent.peak.max(b.peak);
            if recent.elapsed >= Duration::from_secs(1) {
                break;
            }
        }
        let seconds = recent.elapsed.as_secs_f64().max(1e-6);
        self.out_hz = (f64::from(recent.commands) / seconds) as f32;
        self.in_hz = (f64::from(recent.states) / seconds) as f32;
        self.phase_ms = frame.left.as_secs_f32() * 1000.;
        self.step = step;
        self.cut_ms = recent.cut.as_secs_f32() * 1000.;
        self.peak = recent.peak;
        self.revision = self.revision.wrapping_add(1);
    }
}
