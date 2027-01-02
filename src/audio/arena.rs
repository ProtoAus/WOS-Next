// SPDX-License-Identifier: GPL-2.0-or-later
//! The arena's own recordings (NOTICE), held in memory from the start. What
//! they mean and how loud they are is decided in combat/sound.rs; the mixing
//! and the echo are in arena_sound.h.
use super::{Audio, pcm};
use crate::pack::Result;
use std::ffi::c_void;

/// In the order of `FILES`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub(crate) enum Take {
    Swing,
    Bat,
    Wood,
    Stick,
    Impact1,
    Impact2,
    Spark,
    Thunder,
    Catch,
    Grab,
    Fire,
    Bell,
    Bong,
    Dong,
    Birds,
    Ring,
}
const COUNT: usize = 16;
macro_rules! take {
    ($name:literal) => {
        include_bytes!(concat!("../../assets/sounds/arena/", $name, ".wav")) as &[u8]
    };
}
static FILES: [&[u8]; COUNT] = [
    take!("swing"),
    take!("crack_bat"),
    take!("crack_wood"),
    take!("crack_stick"),
    take!("impact1"),
    take!("impact2"),
    take!("spark1"),
    take!("thunder_out"),
    take!("ball_catch"),
    take!("stick_grab"),
    take!("ball_fire"),
    take!("board_bell"),
    take!("board_bong"),
    take!("board_dong"),
    take!("dizzy_birds"),
    take!("dizzy_ring"),
];

/// One sound as it reaches the ear. Same layout as `Shot` in arena_sound.h.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct Heard {
    pub(crate) take: u32,
    pub left: f32,
    pub right: f32,
    /// What reaches the walls.
    pub echo: f32,
    pub pitch: f32,
    /// Low-pass in Hz: distance swallows treble first.
    pub cut: f32,
}
impl Heard {
    /// pan: -1 left to 1 right. The nearer ear keeps the full volume.
    pub fn new(take: Take, volume: f32, pan: f32, pitch: f32, echo: f32) -> Self {
        Self {
            take: take as u32,
            left: volume * (1. - pan).min(1.),
            right: volume * (1. + pan).min(1.),
            echo,
            pitch,
            cut: 20_000.,
        }
    }
    #[cfg(test)]
    pub fn is(&self, take: Take) -> bool {
        self.take == take as u32
    }
}

#[repr(C)]
struct Clip {
    samples: *const f32,
    frames: usize,
    rate: f32,
}
unsafe extern "C" {
    fn sound_arena(sound: *mut c_void, heard: *const Heard);
    fn sound_arena_takes(sound: *mut c_void, takes: *const Clip, count: usize);
}

/// Twice the rate through a windowed sinc. The mixer's own short filter then
/// has an octave of room and leaves no hiss above a 22 kHz recording.
fn double(x: &[f32]) -> Vec<f32> {
    const REACH: isize = 16;
    let mut taps = [0.; REACH as usize];
    for (i, tap) in taps.iter_mut().enumerate() {
        let t = i as f32 + 0.5;
        let a = std::f32::consts::PI * t;
        let w = std::f32::consts::PI * t / REACH as f32;
        *tap = a.sin() / a * (0.42 + 0.5 * w.cos() + 0.08 * (2. * w).cos());
    }
    let at = |i: isize| x.get(i as usize).copied().unwrap_or(0.);
    let mut out = Vec::with_capacity(2 * x.len());
    for i in 0..x.len() as isize {
        out.push(at(i));
        out.push(
            (0..REACH)
                .map(|k| taps[k as usize] * (at(i - k) + at(i + 1 + k)))
                .sum(),
        );
    }
    out
}
/// The weight the old game's stadium versions had: a quarter more below 180 Hz.
fn weigh(x: &mut [f32], rate: f32) {
    let k = 1. - (-std::f32::consts::TAU * 180. / rate).exp();
    let mut low = 0.;
    for v in x {
        low += k * (*v - low);
        *v += 0.25 * low;
    }
}
fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0., |a, b| a.max(b.abs()))
}
fn load(i: usize) -> Result<(Vec<f32>, f32)> {
    let (mut x, mut rate) = pcm::read(FILES[i], 4)?;
    if rate < 32_000. {
        x = double(&x);
        rate *= 2.;
    }
    let heavy = [
        Take::Bat,
        Take::Wood,
        Take::Stick,
        Take::Impact2,
        Take::Fire,
    ];
    if heavy.iter().any(|&t| t as usize == i) {
        weigh(&mut x, rate);
        let gain = (0.95 / peak(&x)).min(1.);
        x.iter_mut().for_each(|v| *v *= gain);
    }
    Ok((x, rate))
}

/// Borrowed by the mixer until it is closed.
pub(super) struct Bank([(Vec<f32>, f32); COUNT]);
impl Bank {
    pub fn open(device: *mut c_void) -> Self {
        let bank = Self(std::array::from_fn(|i| load(i).unwrap_or_default()));
        let clips = bank.0.each_ref().map(|(x, rate)| Clip {
            samples: x.as_ptr(),
            frames: x.len(),
            rate: *rate,
        });
        unsafe { sound_arena_takes(device, clips.as_ptr(), COUNT) };
        bank
    }
}
impl Audio {
    pub(crate) fn arena(&mut self, heard: &Heard) {
        unsafe { sound_arena(self.device.as_ptr(), heard) }
    }
    /// End every voice of this recording.
    pub(crate) fn hush(&mut self, take: Take) {
        let mut stop = Heard::new(take, 0., 0., 1., 0.);
        stop.take |= 128;
        self.arena(&stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_recording_is_whole_and_keeps_its_peak() {
        for i in 0..COUNT {
            let (x, rate) = load(i).unwrap();
            let peak = peak(&x);
            assert!(rate == 44_100. && x.len() > 8_000, "{i}");
            assert!((0.4..0.96).contains(&peak), "{i} {peak}");
        }
        assert_eq!(Take::Ring as usize + 1, COUNT);
    }
    #[test]
    fn doubling_keeps_a_tone_and_adds_no_mirror_of_it() {
        let hz = 6_000.;
        let wave = |i: usize, rate: f32| (std::f32::consts::TAU * hz * i as f32 / rate).sin();
        let x: Vec<f32> = (0..2_000).map(|i| wave(i, 22_050.)).collect();
        for (i, v) in double(&x).iter().enumerate().skip(64).take(3_800) {
            assert!((v - wave(i, 44_100.)).abs() < 0.004, "{i}");
        }
    }
}
