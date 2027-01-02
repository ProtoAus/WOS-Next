// SPDX-License-Identifier: GPL-2.0-or-later
//! Cross-entropy search over a short coast, carve and release. A distribution
//! is local to one branch point: never compare samples from different starts.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct Window {
    sign: f32,
    params: [f32; 3],
}
impl Window {
    pub(super) fn input(self, p: Player, i: usize) -> Result<Input> {
        let [delay, duration, strength] = self.params;
        let start = delay.round() as usize;
        if (start..start + duration.round() as usize).contains(&i) {
            Move::Exit(self.sign * strength, 0).input(p, i)
        } else {
            Move::Coast.input(p, i)
        }
    }
}

pub(super) struct Sampler(u32);
impl Sampler {
    pub(super) fn new(seed: u32) -> Self {
        Self(seed)
    }
    pub(super) fn uniform(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 * (1. / 16777216.)
    }
    pub(super) fn sample(&mut self, elite: &[Window]) -> Window {
        let mut params = [
            self.uniform() * 12.,
            1. + self.uniform() * 12.,
            89. + self.uniform() * 10.,
        ];
        let mut chance = 0.5;
        if elite.len() >= 2 {
            let count = elite.len() as f32;
            chance = (1. + elite.iter().filter(|w| w.sign > 0.).count() as f32) / (2. + count);
            for (i, value) in params.iter_mut().enumerate() {
                let mean = elite.iter().map(|w| w.params[i]).sum::<f32>() / count;
                let variance = elite
                    .iter()
                    .map(|w| (w.params[i] - mean).powi(2))
                    .sum::<f32>()
                    / count;
                let noise = 2. * (self.uniform() + self.uniform() + self.uniform() - 1.5);
                *value = mean + noise * variance.sqrt().max(0.8);
            }
        }
        params[0] = params[0].clamp(0., (STRIDE - 1) as f32);
        params[1] = params[1].clamp(1., STRIDE as f32 - params[0]);
        params[2] = params[2].clamp(88., 102.);
        Window {
            sign: if self.uniform() < chance { 1. } else { -1. },
            params,
        }
    }
}

/// The two equal-sized batches branch from exactly one node. Invalid or
/// truncated samples cannot vote. A cell gets at most one elite vote, even if
/// many window settings clip into the same contact state.
#[derive(Default)]
pub(super) struct Population {
    trials: Vec<(f32, Window, usize)>,
    elite: Vec<Window>,
}
impl Population {
    pub(super) const COUNT: usize = 24;
    pub(super) fn record(&mut self, score: f32, window: Window, id: usize) {
        self.trials.push((score, window, id));
    }
    pub(super) fn sample(&mut self, sampler: &mut Sampler, index: usize, nodes: &[Node]) -> Window {
        if index == Self::COUNT / 2 {
            self.trials.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut cells = BTreeSet::new();
            for &(_, w, id) in &self.trials {
                if cells.insert(nodes[id].cell()) {
                    self.elite.push(w);
                }
                if self.elite.len() == 4 {
                    break;
                }
            }
        }
        sampler.sample(&self.elite)
    }
}

#[test]
fn refit_concentrates_windows_without_collapsing_exploration() -> Result<()> {
    let elite = [Window {
        sign: -1.,
        params: [2., 10., 97.],
    }; 4];
    let mut sampler = Sampler::new(0);
    let mut mirror = Sampler::new(0);
    let mut signs = 0;
    let mut near = 0;
    for _ in 0..256 {
        let w = sampler.sample(&elite);
        let other = mirror.sample(&elite);
        assert_eq!((w.sign, w.params), (other.sign, other.params));
        signs += usize::from(w.sign < 0.);
        near += usize::from((w.params[0] - 2.).abs() <= 2.);
        let [delay, duration, angle] = w.params;
        assert!(delay >= 0. && duration >= 1. && delay + duration <= STRIDE as f32);
        assert!((88. ..=102.).contains(&angle));
        for i in 0..STRIDE {
            assert!(!w.input(Player::default(), i)?.restarts());
        }
    }
    assert!((160..256).contains(&signs));
    assert!(near > 220);
    Ok(())
}
