// SPDX-License-Identifier: GPL-2.0-or-later
//! Offline move preferences for the local mover. A score orders candidate
//! commands at one decision; it is not progress, a probability or a finish.
use crate::{Result, V, check, digest, simulation::Player};

pub const DIM: usize = 28;
pub type Features = [f32; DIM];

// Change the version for any change in feature or action semantics, even if
// DIM stays the same. Neither map identity nor route memory belongs here.
const PREFIX: &[u8] =
    concat!("WOSRANK1/local/", env!("COURSE_ID"), env!("LAB_LOCAL_ID")).as_bytes();
const BODY: usize = PREFIX.len() + 4 + DIM * 4;
const L2: f64 = 0.02;

fn scaled(x: f32, scale: f32) -> f32 {
    x / (scale + x.abs())
}

/// Use the player and target *before* trying the command. Yaw is in degrees,
/// forward in command units (450 = full). Context alone cancels in a pair,
/// so cross it with the action. Coasting without jump is the zero reference.
pub fn features(
    p: Player,
    goal: V,
    wish_yaw: f32,
    forward: f32,
    jump: bool,
    gravity: f32,
) -> Features {
    let [vx, vy, vz] = p.vel;
    let [dx, dy, dz] = std::array::from_fn(|i| goal[i] - p.pos[i]);
    let speed = vx.hypot(vy);
    let (tx, ty) = if speed > 0. {
        (vx / speed, vy / speed)
    } else {
        (0., 0.) // No preferred travel axis at rest.
    };
    let ahead = tx * dx + ty * dy;
    let lateral = tx * dy - ty * dx;
    let (sin, cos) = wish_yaw.to_radians().sin_cos();
    let drive = (forward / 450.).clamp(-1., 1.);
    let (wx, wy) = (drive * cos, drive * sin);
    let along = tx * wx + ty * wy;
    let across = tx * wy - ty * wx;
    let alignment = (wx * dx + wy * dy) / dx.hypot(dy).max(1.);
    // Pair signed lateral quantities so mirroring a transfer preserves its score.
    let steer = across * scaled(lateral, 128.);

    // Ballistic height relative to the target's station, not a rollout. Bound
    // extrapolation for distant goals and slow starts. Positive = above it.
    let time = (ahead / speed.max(1.)).clamp(0., 3.);
    let launch = scaled((vz - 0.5 * gravity * time) * time - dz, 256.);
    let height = scaled(dz, 256.);
    let pace = scaled(speed, 800.);
    let power = drive.abs();
    let jump = f32::from(jump);
    let board = f32::from(p.boarding != 0);
    // Player exposes the face and incoming velocity on a fresh contact only;
    // do not invent a ramp orientation when riding on or in the air.
    let [nx, ny, nz] = p.normal;
    let press = -board * (wx * nx + wy * ny);
    let [ix, iy, iz] = p.incoming;
    let impact = scaled(-(ix * nx + iy * ny + iz * nz), 400.);
    [
        power,
        jump,
        along,
        across.abs(),
        alignment,
        steer,
        power * f32::from(p.grounded != 0),
        power * board,
        power * pace,
        power * scaled(vz, 400.),
        power * height,
        power * launch,
        power * time / 3.,
        power * scaled(gravity, 800.),
        alignment * pace,
        alignment * height,
        alignment * launch,
        steer * pace,
        steer * launch,
        along * pace,
        press,
        press * nz,
        press * height,
        press * launch,
        press * impact,
        jump * height,
        jump * launch,
        jump * pace,
    ]
    .map(|x| x.clamp(-1., 1.))
}

pub struct Model {
    weights: Features,
}

impl Model {
    /// Pairs from the same decision, better command first. Skip indistinguishable
    /// alternatives. Minimize mean log(1 + exp(-w·(a-b))) plus L2/2 * ||w||²
    /// with a fixed full-batch schedule, no shuffling or RNG.
    pub fn fit(pairs: &[(Features, Features)]) -> Result<Self> {
        let mut trace = 0.;
        let mut count = 0.;
        for (a, b) in pairs {
            check(
                a.iter().chain(b).all(|x| x.abs() <= 1.),
                "invalid rank features",
            )?;
            if a != b {
                count += 1.;
                for i in 0..DIM {
                    trace += f64::from(a[i] - b[i]).powi(2);
                }
            }
        }
        check(count > 0., "no distinct rank alternatives")?;
        // Logistic curvature <= 1/4. The trace bounds the largest eigenvalue,
        // giving a safe step even for highly correlated action features.
        let step = 1. / (L2 + 0.25 * trace / count);
        let mut w = [0f64; DIM];
        for _ in 0..96 {
            let mut gain = [0.; DIM];
            for (a, b) in pairs {
                if a == b {
                    continue;
                }
                let mut margin = 0.;
                for i in 0..DIM {
                    margin += w[i] * f64::from(a[i] - b[i]);
                }
                let weight = 1. / (1. + margin.exp());
                for i in 0..DIM {
                    gain[i] += weight * f64::from(a[i] - b[i]);
                }
            }
            for i in 0..DIM {
                w[i] += step * (gain[i] / count - L2 * w[i]);
            }
        }
        Ok(Self {
            weights: w.map(|x| x as f32),
        })
    }

    /// Higher is preferred. Out-of-domain input gets the neutral score.
    pub fn score(&self, f: &Features) -> f32 {
        let mut score = 0.;
        for (x, w) in f.iter().zip(self.weights) {
            if !x.is_finite() || x.abs() > 1. {
                return 0.;
            }
            score += x * w;
        }
        score
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(BODY + 32);
        bytes.extend_from_slice(PREFIX);
        bytes.extend_from_slice(&(DIM as u32).to_le_bytes());
        for w in self.weights {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        bytes.extend_from_slice(&digest(&bytes));
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        check(bytes.len() == BODY + 32, "invalid rank model size")?;
        check(bytes.starts_with(PREFIX), "incompatible local rank model")?;
        let (body, checksum) = bytes.split_at(BODY);
        check(digest(body) == checksum, "corrupt rank model")?;
        let fields = body[PREFIX.len()..].as_chunks::<4>().0;
        check(
            u32::from_le_bytes(fields[0]) == DIM as u32,
            "invalid rank dimension",
        )?;
        let weights = std::array::from_fn(|i| f32::from_le_bytes(fields[i + 1]));
        // Descent from w=0 bounds L2/2 * ||w||² by ln(2), with rounding room.
        let norm_squared: f64 = weights.iter().map(|&w| f64::from(w).powi(2)).sum();
        check(norm_squared * L2 / 2. <= 0.7, "invalid rank weights")?;
        Ok(Self { weights })
    }
}

#[cfg(test)]
mod tests;
