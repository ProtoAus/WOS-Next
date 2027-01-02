// SPDX-License-Identifier: GPL-2.0-or-later
//! A read-only view of the simulation. Never time runs from render frames.
use super::{Course, Kind, Phase};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Display {
    pub elapsed_ms: u64,
    pub stage_ms: Option<u64>,
    pub stage: usize,
    pub stages: usize,
    pub track: usize,
    pub single: bool,
    pub gates: usize,
    pub gates_total: usize,
    pub split_ms: Option<u64>,
    pub previous_ms: Option<u64>,
    pub status: &'static str,
}

#[derive(Clone, Copy)]
pub enum Zone {
    Start,
    Stage,
    Checkpoint,
    End,
}

fn ms(s: f64) -> u64 {
    (s * 1000.).round() as u64
}

impl Course {
    pub fn display(&self, split_seconds: f32) -> Display {
        let r = &self.run;
        let route = &self.tracks[r.track];
        let split = r
            .split
            .filter(|t| ms(r.elapsed - t) < ms(f64::from(split_seconds)));
        let stage_ms = (!r.stage_only && route.starts.len() > 1).then(|| {
            if r.segment == 0 {
                ms(r.elapsed)
            } else {
                ms(r.stage_clock.elapsed(r.elapsed))
            }
        });
        Display {
            elapsed_ms: ms(r.elapsed),
            stage_ms,
            stage: r.segment + 1,
            stages: route.starts.len(),
            track: r.track,
            single: r.stage_only,
            gates: r.gates,
            gates_total: route.checkpoints.len(),
            split_ms: split.map(ms),
            previous_ms: split.and(r.previous).map(ms),
            status: match (r.kind, r.phase) {
                (Kind::Practice, Phase::Handover | Phase::Finished) => "PRACTICE END",
                (Kind::Practice, _) => "PRACTICE",
                (Kind::Segmented, Phase::Handover | Phase::Finished) => "SEGMENTED END",
                (Kind::Segmented, _) => "SEGMENTED",
                (_, Phase::Idle) => "IDLE",
                (_, Phase::Armed) => "ARMED",
                (_, Phase::Running) => "RUNNING",
                (_, Phase::Handover | Phase::Finished) => "FINISHED",
            },
        }
    }

    /// Search hints in timer order for one track. Keep alternate regions together;
    /// only the actual clock, never reaching a centre, can advance the search.
    pub fn guide_targets(&self, track: usize) -> Vec<Vec<crate::V>> {
        let Some(route) = self.tracks.get(track).filter(|r| !r.starts.is_empty()) else {
            return vec![];
        };
        let centers = |regions: &[super::region::Region]| {
            regions
                .iter()
                .map(|r| {
                    let (ring, z) = r.outline();
                    let avg =
                        |axis: usize| ring.iter().map(|p| p[axis]).sum::<f32>() / ring.len() as f32;
                    [avg(0), avg(1), (z[0] + 32.).min(z[1])]
                })
                .collect()
        };
        route
            .starts
            .iter()
            .skip(1)
            .map(|s| centers(&s.regions))
            .chain(route.checkpoints.iter().map(|c| centers(&c.0)))
            .chain(std::iter::once(centers(&route.ends)))
            .collect()
    }

    /// Bounding boxes of the same goals, for seeding a route from the whole
    /// gate instead of the one point at its centre.
    pub fn guide_volumes(&self, track: usize) -> Vec<Vec<(crate::V, crate::V)>> {
        let Some(route) = self.tracks.get(track).filter(|r| !r.starts.is_empty()) else {
            return vec![];
        };
        let boxes = |regions: &[super::region::Region]| {
            regions
                .iter()
                .map(|r| {
                    let (ring, z) = r.outline();
                    let edge = |axis: usize, pick: fn(f32, f32) -> f32| {
                        ring.iter().map(|p| p[axis]).reduce(pick).unwrap()
                    };
                    (
                        [edge(0, f32::min), edge(1, f32::min), z[0]],
                        [edge(0, f32::max), edge(1, f32::max), z[1]],
                    )
                })
                .collect()
        };
        route
            .starts
            .iter()
            .skip(1)
            .map(|s| boxes(&s.regions))
            .chain(route.checkpoints.iter().map(|c| boxes(&c.0)))
            .chain(std::iter::once(boxes(&route.ends)))
            .collect()
    }

    // Visit the actual collision rings. Alternate checkpoint polygons are
    // distinct volumes of the same gate; neither convexify nor join them.
    pub fn outlines(&self, mut emit: impl FnMut(Zone, bool, &[[f32; 2]], [f32; 2])) {
        for (index, track) in self.tracks.iter().enumerate() {
            let mut push = |kind, region: &super::region::Region| {
                let (points, z) = region.outline();
                emit(kind, index != 0, points, z);
            };
            for (i, start) in track.starts.iter().enumerate() {
                let kind = if i == 0 { Zone::Start } else { Zone::Stage };
                for region in &start.regions {
                    push(kind, region);
                }
            }
            for checkpoint in &track.checkpoints {
                for region in &checkpoint.0 {
                    push(Zone::Checkpoint, region);
                }
            }
            for region in &track.ends {
                push(Zone::End, region);
            }
        }
    }
}
