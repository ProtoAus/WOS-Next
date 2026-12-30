// SPDX-License-Identifier: GPL-2.0-or-later
//! Opt-in client-thread timings. Each interval belongs to the preceding
//! successful frame, as in frame-ms.txt. Do all sorting and I/O after play.
use super::{MAX_FRAMES, Work};
use std::time::Instant;

const NAMES: [&str; 18] = [
    "frame",
    "input",
    "simulation",
    "ui",
    "visibility",
    "scene_other",
    "setup",
    "command",
    "swap_wait",
    "pre_input_wait",
    "upload",
    "encode",
    "submit_present",
    "readback_wait",
    "driver_other",
    "sleep",
    "retry",
    "other",
];
struct Sample {
    frame: usize,
    ticks: u32,
    draws: usize,
    index_bytes: usize,
    ui_bytes: u32,
    fx_bytes: u32,
    ms: [f64; NAMES.len()],
}

pub struct FrameProfile {
    samples: Vec<Sample>,
    previous: Option<(usize, Work, f64, u32)>,
    retry: Option<Instant>,
    omitted: usize,
    modes: [usize; 3],
    direct: usize,
}
impl FrameProfile {
    pub fn new(limit: usize) -> Self {
        Self {
            samples: Vec::with_capacity(limit.min(MAX_FRAMES)),
            previous: None,
            retry: None,
            omitted: 0,
            modes: [0; 3],
            direct: 0,
        }
    }
    pub fn record(&mut self, frame: usize, work: Work, visibility: f64, ticks: u32) {
        self.previous = Some((frame, work, visibility, ticks));
    }
    pub fn missed_swap(&mut self, now: Instant) {
        self.retry.get_or_insert(now);
    }
    pub fn finish_interval(&mut self, now: Instant, interval: Option<f64>, pre_wait: f64) {
        // No interval across map changes or before the first successful draw.
        let retry = self.retry.take();
        let (Some(ms), Some((frame, work, visibility, ticks))) = (interval, self.previous.take())
        else {
            return;
        };
        if self.samples.len() == MAX_FRAMES {
            self.omitted += 1;
            return;
        }
        // Include all failed attempts and their SDL backoffs, not just the
        // last delay, without adding any extra clock calls in the retry loop.
        let retry = retry.map_or(0., |start| (now - start).as_secs_f64() * 1000.);
        let [input, sim, ui, scene, _, upload, encode, _, other, sleep] = work.stages(ms);
        let d = work.driver;
        self.modes[d.present_mode as usize] += 1;
        self.direct += d.direct as usize;
        let setup = d.acquire - d.command - d.swap;
        let driver_other = d.submit - d.present - d.readback_wait;
        self.samples.push(Sample {
            frame,
            ticks,
            draws: work.draws,
            index_bytes: work.index_bytes,
            ui_bytes: d.ui_bytes,
            fx_bytes: d.fx_bytes,
            ms: [
                ms,
                input,
                sim,
                ui,
                visibility,
                (scene - visibility).max(0.),
                setup as f64 * 1e-6,
                d.command as f64 * 1e-6,
                d.swap as f64 * 1e-6,
                pre_wait,
                upload,
                encode,
                d.present as f64 * 1e-6,
                d.readback_wait as f64 * 1e-6,
                driver_other as f64 * 1e-6,
                sleep,
                (retry - pre_wait).max(0.),
                (other - retry.max(pre_wait)).max(0.),
            ],
        });
    }
    pub fn report(mut self) {
        let samples = &mut self.samples;
        let n = samples.len();
        let index: usize = samples.iter().map(|s| s.index_bytes).sum();
        let ui: u64 = samples.iter().map(|s| u64::from(s.ui_bytes)).sum();
        let fx: u64 = samples.iter().map(|s| u64::from(s.fx_bytes)).sum();
        let [immediate, vsync, mailbox] = self.modes;
        print!(
            "frame_profile {{\"intervals\":{n},\"omitted\":{},\"immediate\":{immediate},\"vsync\":{vsync},\"mailbox\":{mailbox},\"direct\":{},\"index_bytes\":{index},\"ui_bytes\":{ui},\"fx_bytes\":{fx},\"ms\":{{",
            self.omitted, self.direct
        );
        if n > 0 {
            let mut times = Vec::with_capacity(n);
            for (i, name) in NAMES.iter().enumerate() {
                times.clear();
                times.extend(samples.iter().map(|s| s.ms[i]));
                let mean = times.iter().sum::<f64>() / n as f64;
                times.sort_unstable_by(f64::total_cmp);
                // Nearest rank, matching the offline frame analysis.
                let pct = |p: usize| times[(n * p).div_ceil(1000) - 1];
                let sep = if i == 0 { "" } else { "," };
                print!(
                    "{sep}\"{name}\":{{\"mean\":{mean:.6},\"p95\":{:.6},\"p99\":{:.6},\"p999\":{:.6},\"max\":{:.6}}}",
                    pct(950),
                    pct(990),
                    pct(999),
                    times[n - 1]
                );
            }
        }
        println!("}}}}");
        samples.sort_unstable_by(|a, b| b.ms[0].total_cmp(&a.ms[0]).then(a.frame.cmp(&b.frame)));
        for s in samples.iter().take(5) {
            print!(
                "frame_spike {{\"frame\":{},\"ticks\":{},\"draws\":{},\"index_bytes\":{},\"ui_bytes\":{},\"fx_bytes\":{},\"ms\":{{",
                s.frame, s.ticks, s.draws, s.index_bytes, s.ui_bytes, s.fx_bytes
            );
            for (i, name) in NAMES.iter().enumerate() {
                let sep = if i == 0 { "" } else { "," };
                print!("{sep}\"{name}\":{:.6}", s.ms[i]);
            }
            println!("}}}}");
        }
    }
}
