// SPDX-License-Identifier: GPL-2.0-or-later
//! All costs are wall times on the client thread. Never block on the GPU
//! for a sample. Fixed-size time buckets retain peaks even above 1000 FPS.
mod profile;
pub use profile::FrameProfile;
#[cfg(test)]
mod tick_tests;
mod ticks;
use crate::{console::Console, input::Frame};
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use ticks::TickGraph;

pub const COLS: usize = 100;
const BIN_MS: f64 = 100.;
pub const STEP: Duration = Duration::from_millis(15);

#[derive(Default, Copy, Clone, PartialEq, Eq)]
pub struct Mode {
    pub budget: u8,
    pub pipeline: u8,
    pub graph: u8,
    pub times: bool,
}
impl Mode {
    pub fn read(c: &Console) -> Self {
        Self {
            budget: c.num("r_budget") as u8,
            pipeline: c.num("r_pipelinehud") as u8,
            graph: c.num("net_graph") as u8,
            times: c.on("r_frametime"),
        }
    }
    pub fn active(self) -> bool {
        self != Self::default()
    }
    pub fn frame_metrics(self) -> bool {
        self.budget != 0 || self.pipeline != 0 || self.times
    }
}

// Matches Driver in gpu.c, in nanoseconds. ui_record is a subset of upload
// and encode; oldest is an observed age, NOT elapsed GPU execution time.
#[repr(C)]
#[derive(Default, Copy, Clone)]
pub struct Driver {
    pub acquire: u64,
    pub upload: u64,
    pub encode: u64,
    pub submit: u64,
    pub ui_record: u64,
    pub oldest: u64,
    pub pending: u32,
    pub passes: u32,
    // Subsets of acquire and submit, respectively. SDL presents on submit;
    // readback_wait is only for explicitly requested screenshots.
    pub command: u64,
    pub swap: u64,
    pub present: u64,
    pub readback_wait: u64,
    pub ui_bytes: u32,
    pub fx_bytes: u32,
    pub present_mode: u32,
    pub direct: u32,
}
const _: () = assert!(std::mem::size_of::<Driver>() == 104);

#[derive(Default, Copy, Clone)]
pub struct Work {
    pub input: f64,
    pub sim: f64,
    pub ui: f64,
    pub render: f64,
    pub sleep: f64,
    pub driver: Driver,
    pub draws: usize,
    pub triangles: usize,
    pub quads: usize,
    pub index_bytes: usize,
}
pub const STAGES: usize = 10;
impl Work {
    fn stages(&self, interval: f64) -> [f64; STAGES] {
        let d = self.driver;
        let driver = [d.acquire, d.upload, d.encode, d.submit].map(|n| n as f64 * 1e-6);
        // Driver calls are inside render; ui_record is already inside those calls.
        // Gaps between timers and any skipped presentations belong to Other.
        let scene = (self.render - driver.iter().sum::<f64>()).max(0.);
        let other = (interval - self.input - self.sim - self.ui - self.render - self.sleep).max(0.);
        [
            self.input, self.sim, self.ui, scene, driver[0], driver[1], driver[2], driver[3],
            other, self.sleep,
        ]
    }
}

#[derive(Default, Copy, Clone)]
pub struct Bucket {
    pub peak: f32,
    pub stages: [f32; STAGES],
    pub queue: u32,
    frames: usize,
    sum: [f64; STAGES],
    stage_peak: [f32; STAGES],
    record: f64,
    oldest: u64,
}
impl Bucket {
    fn tick(&mut self, ms: f64, work: Work) {
        let stages = work.stages(ms);
        // Keep one real frame per column. Independent stage maxima would
        // add up to a fictitious stall that never occurred.
        if ms as f32 >= self.peak {
            self.peak = ms as f32;
            self.stages = stages.map(|v| v as f32);
        }
        self.frames += 1;
        for (i, v) in stages.into_iter().enumerate() {
            self.sum[i] += v;
            self.stage_peak[i] = self.stage_peak[i].max(v as f32);
        }
        self.record += work.driver.ui_record as f64 * 1e-6;
        self.oldest = self.oldest.max(work.driver.oldest);
        self.queue = self.queue.max(work.driver.pending);
    }
    pub fn screen_wait(&self) -> f32 {
        self.stage_peak[4]
    }
}

#[derive(Default, Copy, Clone)]
pub struct Snapshot {
    pub mean: [f32; STAGES],
    pub peak: [f32; STAGES],
    pub frame: f32,
    pub low1: f32,
    pub low01: f32,
    pub worst: f32,
    pub last: Work,
    pub driver_ui: f32,
    pub oldest: f32,
    pub pending: u32,
    pub fields: [f32; 2], // requested cap and vsync
}

// Exact frame-start intervals, including stalls. Limit storage even when
// uncapped; 65,536 frames cover the full plot through 6,553 FPS.
const MAX_FRAMES: usize = 65_536;
#[derive(Default)]
struct FrameTimes {
    samples: VecDeque<f64>,
    scratch: Vec<f64>,
}
impl FrameTimes {
    fn push(&mut self, ms: f64) {
        if self.samples.len() == MAX_FRAMES {
            self.samples.pop_back();
        }
        self.samples.push_front(ms);
    }
    fn publish(&mut self, s: &mut Snapshot) {
        // Partition only at the panel refresh rate, never sort on submission.
        // A low is throughput over the slowest fraction, not a percentile.
        let times = &mut self.scratch;
        times.clear();
        let (a, b) = self.samples.as_slices();
        times.extend_from_slice(a);
        times.extend_from_slice(b);
        let n = times.len();
        s.frame = (times.iter().sum::<f64>() / n as f64) as f32;
        let slow = (n / 100).max(1);
        let slower = (n / 1000).max(1);
        times.select_nth_unstable_by(slow - 1, |a, b| b.total_cmp(a));
        let tail = &mut times[..slow];
        s.low1 = (1000. * slow as f64 / tail.iter().sum::<f64>()) as f32;
        tail.select_nth_unstable_by(slower - 1, |a, b| b.total_cmp(a));
        s.low01 = (1000. * slower as f64 / tail[..slower].iter().sum::<f64>()) as f32;
    }
}

#[derive(Default)]
struct Totals {
    frames: u64,
    elapsed: f64,
    ticks_in: u64,
    ticks_out: u64,
    ui: f64,
    record: f64,
    quads: u64,
    draws: u64,
}

pub struct Telemetry {
    pub mode: Mode,
    pub snapshot: Snapshot,
    pub revision: u64,
    buckets: [Bucket; COLS],
    head: usize,
    bin: f64,
    times: FrameTimes,
    totals: Totals,
    previous: Option<Work>,
    pub graph: TickGraph,
}
impl Default for Telemetry {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            snapshot: Snapshot::default(),
            revision: 0,
            buckets: [Bucket::default(); COLS],
            head: 0,
            bin: 0.,
            times: FrameTimes::default(),
            totals: Totals::default(),
            previous: None,
            graph: TickGraph::default(),
        }
    }
}
impl Telemetry {
    pub fn configure(&mut self, next: Mode) {
        if self.mode == next {
            return;
        }
        if self.mode.graph == 0 && next.graph != 0 {
            self.graph.reset();
        }
        if !self.mode.frame_metrics() && next.frame_metrics() {
            self.buckets.fill(Bucket::default());
            self.head = 0;
            self.bin = 0.;
            self.previous = None;
            self.snapshot = Snapshot::default();
            self.times.samples.clear();
        }
        // Enabling the plot while a cost panel is already active should
        // show lows for the same columns, not a stale or empty reading.
        if next.times && !self.mode.times && !self.times.samples.is_empty() {
            self.times.publish(&mut self.snapshot);
        }
        self.mode = next;
        self.revision += 1;
    }
    pub fn history(&self) -> impl DoubleEndedIterator<Item = &Bucket> {
        self.buckets[self.head + 1..]
            .iter()
            .chain(&self.buckets[..=self.head])
    }
    pub fn moved(&mut self, frame: &Frame, step: Duration) {
        self.totals.ticks_in += frame.states as u64;
        self.totals.ticks_out += frame.ticks as u64;
        if self.mode.graph != 0 {
            self.graph.observe(frame, step);
        }
    }
    pub fn submit(&mut self, work: Work, interval: Option<f64>, fields: [f32; 2]) {
        let totals = &mut self.totals;
        totals.frames += 1;
        totals.ui += work.ui;
        totals.record += work.driver.ui_record as f64 * 1e-6;
        totals.quads += work.quads as u64;
        totals.draws += u64::from(work.quads > 0);
        self.snapshot.fields = fields;
        let Some(prev) = self.previous.replace(work) else {
            self.snapshot.last = work;
            self.revision += 1;
            return;
        };
        let Some(ms) = interval.filter(|ms| ms.is_finite() && *ms > 0.) else {
            return;
        };
        totals.elapsed += ms;
        if !self.mode.frame_metrics() {
            return;
        }
        self.bin += ms;
        let advance = (self.bin / BIN_MS) as usize;
        self.bin %= BIN_MS;
        for _ in 0..advance.min(COLS) {
            self.head = (self.head + 1) % COLS;
            self.buckets[self.head] = Bucket::default();
        }
        self.buckets[self.head].tick(ms, prev);
        self.times.push(ms);
        // Local ticks update independently. The frame panels share one
        // refresh per 100 ms, plus the first interval after enabling them.
        if advance == 0 && self.snapshot.worst != 0. {
            return;
        }
        let mut recent = Bucket::default();
        let mut frames = 0;
        let mut worst = 0f32;
        for (i, b) in self.history().rev().enumerate() {
            worst = worst.max(b.peak);
            frames += b.frames;
            if i < 10 {
                recent.frames += b.frames;
                for j in 0..STAGES {
                    recent.sum[j] += b.sum[j];
                    recent.stage_peak[j] = recent.stage_peak[j].max(b.stage_peak[j]);
                }
                recent.record += b.record;
                recent.oldest = recent.oldest.max(b.oldest);
                recent.queue = recent.queue.max(b.queue);
            }
        }
        let s = &mut self.snapshot;
        let n = recent.frames as f64;
        s.mean = recent.sum.map(|v| (v / n) as f32);
        s.peak = recent.stage_peak;
        s.driver_ui = (recent.record / n) as f32;
        s.oldest = recent.oldest as f32 * 1e-6;
        s.pending = recent.queue;
        s.last = prev;
        s.worst = worst;
        self.times.samples.truncate(frames);
        if self.mode.times {
            self.times.publish(s);
        }
        self.revision += 1;
    }
    pub fn report(&self) {
        let t = &self.totals;
        if t.frames == 0 {
            return;
        }
        let n = t.frames as f64;
        println!(
            "telemetry {{\"frames\":{},\"ticks_in\":{},\"ticks_out\":{},\"elapsed_ms\":{:.3},\"ui_ms\":{:.6},\"ui_record_ms\":{:.6},\"ui_quads\":{:.2},\"ui_draws\":{:.3}}}",
            t.frames,
            t.ticks_in,
            t.ticks_out,
            t.elapsed,
            t.ui / n,
            t.record / n,
            t.quads as f64 / n,
            t.draws as f64 / n
        );
    }
}

pub fn since(mark: Option<Instant>) -> f64 {
    mark.map_or(0., |t| t.elapsed().as_secs_f64() * 1000.)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peaks_survive_a_busy_bin_and_expire() {
        let mut t = Telemetry::default();
        t.configure(Mode {
            times: true,
            ..Default::default()
        });
        t.submit(Work::default(), None, [0.; 2]);
        for ms in [4., 37., 1., 58., 4.] {
            t.submit(Work::default(), Some(ms), [0.; 2]);
        }
        assert_eq!(t.history().rev().nth(1).unwrap().peak, 37.);
        assert_eq!(t.snapshot.worst, 58.);
        for _ in 0..11000 {
            t.submit(Work::default(), Some(1.), [0.; 2]);
        }
        assert_eq!(t.snapshot.worst, 1.);
        assert_eq!((t.snapshot.low1, t.snapshot.low01), (1000., 1000.));
    }
    #[test]
    fn lows_use_the_slowest_frames_not_percentiles_or_bucket_peaks() {
        let mut t = Telemetry::default();
        t.configure(Mode {
            times: true,
            ..Mode::default()
        });
        t.submit(Work::default(), None, [0.; 2]);
        // 2,000 samples, exactly 2,200 ms. The slowest two frames
        // take 148 ms, the slowest twenty take 220 ms.
        for ms in std::iter::repeat_n(1., 1980)
            .chain(std::iter::repeat_n(4., 18))
            .chain([48., 100.])
        {
            t.submit(Work::default(), Some(ms), [0.; 2]);
        }
        let s = t.snapshot;
        assert_eq!(s.frame, 1.1);
        assert!((s.low1 - 20_000. / 220.).abs() < 0.001);
        assert!((s.low01 - 2_000. / 148.).abs() < 0.001);
        assert_eq!(s.worst, 100.);
        t.submit(Work::default(), Some(12_000.), [0.; 2]);
        assert_eq!(t.snapshot.frame, 12_000.);
        assert_eq!(t.snapshot.low1, 1000. / 12_000.);
        assert_eq!(t.snapshot.low01, t.snapshot.low1);
    }
    #[test]
    fn budget_stacks_one_complete_previous_frame_including_cap_and_gaps() {
        let mut t = Telemetry::default();
        t.configure(Mode {
            budget: 2,
            ..Mode::default()
        });
        let work = Work {
            input: 1.,
            sim: 2.,
            ui: 3.,
            render: 30.,
            sleep: 10.,
            driver: Driver {
                acquire: 5_000_000,
                upload: 6_000_000,
                encode: 7_000_000,
                submit: 8_000_000,
                ui_record: 1_000_000,
                ..Driver::default()
            },
            ..Work::default()
        };
        let other = Work {
            input: 20.,
            ..Work::default()
        };
        let fields = [20., 0.];
        t.submit(other, None, fields);
        t.submit(work, Some(20.), fields);
        t.submit(other, Some(55.), fields);
        t.submit(other, Some(25.), fields);
        let b = t.history().rev().nth(1).unwrap();
        assert_eq!(b.stages, [1., 2., 3., 4., 5., 6., 7., 8., 9., 10.]);
        assert_eq!(b.peak, b.stages.iter().sum::<f32>());
        assert_eq!(t.snapshot.peak[0], 20.);
        assert_eq!(t.snapshot.peak[9], 10.);
        assert!((t.snapshot.mean.iter().sum::<f32>() - 100. / 3.).abs() < 0.001);
        assert!(t.times.scratch.is_empty());
    }
    #[test]
    fn frame_cache_is_idle_for_local_ticks_and_between_refreshes() {
        let mut t = Telemetry::default();
        t.configure(Mode {
            graph: 1,
            ..Mode::default()
        });
        t.submit(Work::default(), None, [0.; 2]);
        t.submit(Work::default(), Some(1.), [0.; 2]);
        assert_eq!(t.times.samples.capacity(), 0);
        assert_eq!(t.times.scratch.capacity(), 0);
        t.configure(Mode {
            times: true,
            ..Mode::default()
        });
        t.submit(Work::default(), None, [0.; 2]);
        t.submit(Work::default(), Some(1.), [0.; 2]);
        let first = t.revision;
        for _ in 0..98 {
            t.submit(Work::default(), Some(1.), [0.; 2]);
        }
        assert_eq!(t.revision, first);
        t.submit(Work::default(), Some(1.), [0.; 2]);
        assert_eq!(t.revision, first + 1);
    }
    #[test]
    fn ticks_are_observed_not_assumed() {
        let mut t = Telemetry::default();
        t.configure(Mode {
            graph: 3,
            ..Default::default()
        });
        assert!(!t.mode.frame_metrics());
        for _ in 0..5 {
            t.moved(
                &Frame {
                    ticks: 1,
                    elapsed: STEP,
                    ..Default::default()
                },
                STEP,
            );
            t.moved(
                &Frame {
                    ticks: 3,
                    states: 2,
                    elapsed: Duration::from_millis(185),
                    ..Default::default()
                },
                STEP,
            );
        }
        assert_eq!((t.graph.out_hz, t.graph.in_hz), (20., 10.));
        assert_eq!(t.graph.peak, 2);
        t.moved(
            &Frame {
                ticks: 16,
                states: 16,
                elapsed: Duration::from_millis(600),
                cut: Duration::from_millis(350),
                ..Default::default()
            },
            STEP,
        );
        assert!((t.graph.cut_ms - 350.).abs() < 0.01);
        assert_eq!((t.totals.ticks_out, t.totals.ticks_in), (36, 26));
    }
}
