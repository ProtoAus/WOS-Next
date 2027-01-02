// SPDX-License-Identifier: GPL-2.0-or-later
//! Matrix adaptation evolution strategy (Beyer and Sendhoff, 2017). Moves many
//! numbers together and learns which of them have to move together. Only ever
//! asked about changes to one line on one leg, and forgotten afterwards.
use super::steering::Sampler;

pub(super) struct Adapt {
    size: usize,
    mean: Vec<f32>,
    sigma: f32,
    /// Row-major transform from independent to useful directions.
    shape: Vec<f32>,
    path: Vec<f32>,
    asked: Vec<Vec<f32>>,
    weights: Vec<f32>,
}
impl Adapt {
    pub fn new(size: usize, count: usize, sigma: f32) -> Self {
        let half = count / 2;
        let raw: Vec<f32> = (0..half)
            .map(|i| (half as f32 + 0.5).ln() - (i as f32 + 1.).ln())
            .collect();
        let sum: f32 = raw.iter().sum();
        let mut shape = vec![0.; size * size];
        for i in 0..size {
            shape[i * size + i] = 1.;
        }
        Self {
            size,
            mean: vec![0.; size],
            sigma,
            shape,
            path: vec![0.; size],
            asked: vec![],
            weights: raw.iter().map(|w| w / sum).collect(),
        }
    }
    pub fn sigma(&self) -> f32 {
        self.sigma
    }
    fn turn(&self, z: &[f32]) -> Vec<f32> {
        let rows = self.shape.chunks_exact(self.size);
        rows.map(|r| r.iter().zip(z).map(|(a, b)| a * b).sum())
            .collect()
    }
    /// The next candidates. The first is the mean itself.
    pub fn ask(&mut self, random: &mut Sampler) -> Vec<Vec<f32>> {
        let count = self.weights.len() * 2;
        let mut normal = || {
            let (a, b) = (random.uniform().max(1e-7), random.uniform());
            (-2. * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos()
        };
        self.asked = (0..count)
            .map(|i| {
                let scale = if i == 0 { 0. } else { 1. };
                (0..self.size).map(|_| scale * normal()).collect()
            })
            .collect();
        let point = |z: &Vec<f32>| {
            let d = self.turn(z);
            self.mean
                .iter()
                .zip(d)
                .map(|(m, d)| m + self.sigma * d)
                .collect()
        };
        self.asked.iter().map(point).collect()
    }
    /// How good each of them was, higher is better.
    pub fn tell(&mut self, values: &[f32]) {
        let n = self.size;
        let mut order: Vec<usize> = (0..values.len().min(self.asked.len())).collect();
        order.sort_by(|&a, &b| values[b].total_cmp(&values[a]));
        let best: Vec<(f32, &Vec<f32>)> = self
            .weights
            .iter()
            .zip(order)
            .filter(|(_, i)| values[*i].is_finite())
            .map(|(w, i)| (*w, &self.asked[i]))
            .collect();
        if best.is_empty() {
            self.sigma *= 0.5;
            return;
        }
        let sum: f32 = best.iter().map(|b| b.0).sum();
        let eff = sum * sum / best.iter().map(|b| b.0 * b.0).sum::<f32>();
        let nf = n as f32;
        let (cs, c1) = (
            (eff + 2.) / (nf + eff + 5.),
            2. / ((nf + 1.3).powi(2) + eff),
        );
        let cw = (1. - c1).min(2. * (eff - 2. + 1. / eff).max(0.) / ((nf + 2.).powi(2) + eff));
        let centre: Vec<f32> = (0..n)
            .map(|k| best.iter().map(|(w, z)| w / sum * z[k]).sum())
            .collect();
        for (m, d) in self.mean.iter_mut().zip({
            let rows = self.shape.chunks_exact(n);
            rows.map(|r| r.iter().zip(&centre).map(|(a, b)| a * b).sum::<f32>())
        }) {
            *m += self.sigma * d;
        }
        let gain = (eff * cs * (2. - cs)).sqrt();
        for (p, c) in self.path.iter_mut().zip(&centre) {
            *p = (1. - cs) * *p + gain * c;
        }
        // shape *= 1 + c1/2 (path path' - 1) + cw/2 (sum w z z' - 1)
        let mut change = vec![0.; n * n];
        for i in 0..n {
            for j in 0..n {
                let zz: f32 = best.iter().map(|(w, z)| w / sum * z[i] * z[j]).sum();
                let one = f32::from(u8::from(i == j));
                change[i * n + j] =
                    one + 0.5 * c1 * (self.path[i] * self.path[j] - one) + 0.5 * cw * (zz - one);
            }
        }
        let mut shape = vec![0.; n * n];
        for i in 0..n {
            for k in 0..n {
                let a = self.shape[i * n + k];
                for j in 0..n {
                    shape[i * n + j] += a * change[k * n + j];
                }
            }
        }
        self.shape = shape;
        let length = self.path.iter().map(|p| p * p).sum::<f32>().sqrt();
        let usual = nf.sqrt() * (1. - 1. / (4. * nf) + 1. / (21. * nf * nf));
        let damp = 1. + cs + 2. * (((eff - 1.) / (nf + 1.)).sqrt() - 1.).max(0.);
        self.sigma *= (cs / damp * (length / usual - 1.)).clamp(-0.5, 0.5).exp();
    }
}

#[test]
fn it_follows_a_narrow_bent_valley() {
    // Twelve numbers that are only good together, each tied to the one before.
    let value = |x: &Vec<f32>| {
        -x.iter()
            .enumerate()
            .map(|(i, v)| {
                let want = if i == 0 { 1. } else { 0.5 * x[i - 1] + 0.3 };
                (v - want).powi(2) * if i % 2 == 0 { 1. } else { 30. }
            })
            .sum::<f32>()
    };
    let mut a = Adapt::new(12, 48, 0.3);
    let mut random = Sampler::new(5);
    let mut best = f32::NEG_INFINITY;
    for _ in 0..200 {
        let values: Vec<f32> = a.ask(&mut random).iter().map(value).collect();
        best = values.iter().copied().fold(best, f32::max);
        a.tell(&values);
    }
    assert!(best > -1e-3, "{best}");
}
