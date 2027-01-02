// SPDX-License-Identifier: GPL-2.0-or-later
//! One cosmetic wreck. Only rigid poses cross the boundary; the solver never
//! reads or writes movement state. Box3D works near the initial pelvis to keep
//! joint and contact precision independent of the map coordinates.
use super::rig::{Joint, Pose};
use std::{
    ffi::c_void,
    ptr::{self, NonNull},
    sync::{Mutex, MutexGuard},
};

const _: () = assert!(size_of::<Joint>() == 32);
unsafe extern "C" {
    fn rider_doll_new(
        pose: *const Joint,
        velocity: *const f32,
        floor_distance: f32,
        wall: *const f32,
        points: *const f32,
        triangles: i32,
        broken: u32,
        motion: *const [f32; 6],
    ) -> *mut c_void;
    fn rider_doll_step(world: *mut c_void, pose: *mut Joint) -> bool;
    fn rider_doll_drop(world: *mut c_void);
}

// Box3D's world registry and length scale are process-global. Never block
// another crash on a live effect, even if called from a different thread.
static ACTIVE: Mutex<()> = Mutex::new(());

// Unsimulated joints keep their animated offsets: boots, spine, head, gloves.
const CHILDREN: [(usize, usize); 6] = [(3, 2), (6, 5), (8, 7), (10, 9), (13, 12), (16, 15)];

/// The solid parts in the order of rider_physics.c: joint, mass, and how far
/// its middle is up the joint.
pub const PARTS: [(usize, f32, f32); 11] = [
    (0, 11., 0.),
    (7, 16., 10.),
    (9, 5., 7.),
    (1, 6., -6.75),
    (4, 6., -6.75),
    (11, 3., -5.5),
    (14, 3., -5.5),
    (2, 4., -8.4),
    (5, 4., -8.4),
    (12, 2., -7.8),
    (15, 2., -7.8),
];

pub struct Doll {
    world: NonNull<c_void>,
    _slot: MutexGuard<'static, ()>,
    origin: [f32; 3],
    offsets: [Joint; CHILDREN.len()],
    pose: Pose,
    awake: bool,
}

fn point(v: [f32; 3]) -> bool {
    v.into_iter().all(|x| x.abs() <= 1_048_576.)
}

fn valid(joint: &Joint) -> bool {
    let norm = joint.q.iter().map(|x| x * x).sum::<f32>();
    point(joint.pos()) && joint.p[3] == 0. && (norm - 1.).abs() < 0.001
}

impl Doll {
    #[cfg(test)]
    fn new(
        pose: &Pose,
        velocity: [f32; 3],
        floor_z: f32,
        wall: Option<([f32; 3], [f32; 3])>,
    ) -> Option<Self> {
        Self::launch(pose, velocity, floor_z, wall, &mut [], 0)
    }
    pub fn launch(
        pose: &Pose,
        velocity: [f32; 3],
        floor_z: f32,
        wall: Option<([f32; 3], [f32; 3])>,
        mesh: &mut [[[f32; 3]; 3]],
        broken: u32,
    ) -> Option<Self> {
        Self::start(pose, velocity, floor_z, wall, mesh, broken, None)
    }
    /// Struck: every part starts with its own velocity and spin.
    #[cfg(feature = "rooms")]
    pub fn struck(
        pose: &Pose,
        motion: &[[f32; 6]; PARTS.len()],
        mesh: &mut [[[f32; 3]; 3]],
    ) -> Option<Self> {
        if !motion.iter().flatten().all(|v| v.abs() <= 8192.) || mesh.is_empty() {
            return None;
        }
        let low = pose[0].pos()[2];
        Self::start(pose, [0.; 3], low, None, mesh, 0, Some(motion))
    }
    fn start(
        pose: &Pose,
        velocity: [f32; 3],
        floor_z: f32,
        wall: Option<([f32; 3], [f32; 3])>,
        mesh: &mut [[[f32; 3]; 3]],
        broken: u32,
        motion: Option<&[[f32; 6]; PARTS.len()]>,
    ) -> Option<Self> {
        let origin = pose[0].pos();
        if mesh.len() > 2048 {
            return None;
        }
        for v in mesh.iter_mut().flatten() {
            for (x, o) in v.iter_mut().zip(origin) {
                *x -= o;
                if !(x.abs() < 4096.) {
                    return None;
                }
            }
        }
        let floor_distance = origin[2] - floor_z;
        if !pose.iter().all(valid) || !(0. ..=4096.).contains(&floor_distance) {
            return None;
        }
        let mut local = *pose;
        for joint in &mut local {
            for (x, o) in joint.p.iter_mut().zip(origin) {
                *x -= o;
            }
            if joint.pos().into_iter().any(|x| x.abs() > 64.) {
                return None;
            }
        }
        let offsets = CHILDREN.map(|(child, parent)| local[parent].inverse().concat(local[child]));
        let plane = if let Some((at, normal)) = wall {
            let length = normal.iter().map(|x| x * x).sum::<f32>().sqrt();
            if !point(at) || !length.is_finite() || length < 0.0001 {
                return None;
            }
            let [x, y, z] = normal.map(|n| n / length);
            let distance =
                (origin[0] - at[0]) * x + (origin[1] - at[1]) * y + (origin[2] - at[2]) * z;
            if !(0. ..=4096.).contains(&distance) {
                return None;
            }
            Some([x, y, z, distance])
        } else {
            None
        };
        let speed = velocity.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !speed.is_finite() {
            return None;
        }
        let velocity = velocity.map(|v| v * (600. / speed.max(600.)));
        let slot = ACTIVE.try_lock().ok()?;
        // SAFETY: exclusive slot; C copies the 17 validated transforms, the
        // velocity triple, optional plane, 9 finite floats per triangle and
        // the optional six per part.
        let world = NonNull::new(unsafe {
            rider_doll_new(
                local.as_ptr(),
                velocity.as_ptr(),
                floor_distance,
                plane.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
                mesh.as_ptr().cast(),
                mesh.len() as i32,
                broken,
                motion.map_or(ptr::null(), |m| m.as_ptr()),
            )
        })?;
        Some(Self {
            world,
            _slot: slot,
            origin,
            offsets,
            pose: *pose,
            awake: true,
        })
    }

    #[cfg(feature = "rooms")]
    pub fn awake(&self) -> bool {
        self.awake
    }
    /// One 1/60 s tick. Sleep or a numerical failure freezes the last good pose.
    pub fn step(&mut self) -> Pose {
        if !self.awake {
            return self.pose;
        }
        let mut next = [Joint::default(); 17];
        // SAFETY: exclusive live world and writable storage for all 17 joints.
        self.awake = unsafe { rider_doll_step(self.world.as_ptr(), next.as_mut_ptr()) };
        for ((child, parent), offset) in CHILDREN.into_iter().zip(self.offsets) {
            next[child] = next[parent].concat(offset);
        }
        for joint in &mut next {
            for (x, o) in joint.p.iter_mut().zip(self.origin) {
                *x += o;
            }
        }
        if next.iter().all(valid) {
            self.pose = next;
        } else {
            self.awake = false;
        }
        self.pose
    }
}

impl Drop for Doll {
    fn drop(&mut self) {
        // SAFETY: sole owner; the guard is released after this destructor.
        unsafe { rider_doll_drop(self.world.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::super::rig::sample;
    use super::*;

    #[test]
    #[ignore = "release-only cosmetic solver cost, run in isolation"]
    fn step_cost() {
        let _serial = crate::rider::SOLVER_TEST.lock().unwrap();
        let mut steps = Vec::with_capacity(1200);
        let mut startup = Vec::new();
        for run in 0..20 {
            let input = super::super::rig::animate([7., 34., run as f32 / 20.], 0., 0., 0., false);
            let start = std::time::Instant::now();
            let mut doll = Doll::new(
                &input,
                [360., 0., 10.],
                0.,
                Some(([18., 0., 0.], [-1., 0., 0.])),
            )
            .unwrap();
            startup.push(start.elapsed().as_nanos());
            for _ in 0..60 {
                let t = std::time::Instant::now();
                std::hint::black_box(doll.step());
                steps.push(t.elapsed().as_nanos());
            }
        }
        startup.sort_unstable();
        steps.sort_unstable();
        eprintln!(
            "one 11-body doll: create median {} ns, max {} ns; 1200 steps p50/p95/p99 {} / {} / {} ns",
            startup[10], startup[19], steps[600], steps[1140], steps[1188]
        );
    }
    #[test]
    fn rejects_invalid_transforms_velocities_and_planes() {
        let pose = sample([0.; 3]);
        let mut bad = pose;
        bad[10].q = [0.; 4];
        assert!(Doll::new(&bad, [0.; 3], 0., None).is_none());
        bad = pose;
        bad[4].p[0] = f32::NAN;
        assert!(Doll::new(&bad, [0.; 3], 0., None).is_none());
        assert!(Doll::new(&pose, [f32::INFINITY; 3], 0., None).is_none());
        assert!(Doll::new(&pose, [0.; 3], f32::NAN, None).is_none());
        assert!(Doll::new(&pose, [0.; 3], 0., Some(([0.; 3], [0.; 3]))).is_none());
    }

    #[test]
    #[ignore = "release cost with pinned map; run in isolation"]
    fn mapped_crash_cost() -> crate::pack::Result<()> {
        use crate::{maps, play::surf::Surf};
        use std::time::Instant;
        let _serial = crate::rider::SOLVER_TEST.lock().unwrap();
        let (files, _) = maps::load_level("surf_anubis", true, false)?;
        let scenery = Surf::scenery(&files)?;
        let origin = Surf::read(&files)?.spawn.pos;
        let mut begin = Vec::new();
        let mut steps = Vec::new();
        let mut triangles = 0;
        for _ in 0..32 {
            let mut pose = sample([0.; 3]);
            let start = Instant::now();
            let mut mesh = scenery.wreck_mesh(origin);
            triangles = mesh.len();
            assert!(triangles > 0 && triangles <= 2048);
            let mut doll = Doll::launch(
                &pose,
                [168., 0., 0.],
                0.,
                None,
                &mut mesh,
                (1 << 11) | (1 << 4),
            )
            .unwrap();
            begin.push(start.elapsed().as_nanos());
            for _ in 0..120 {
                let tick = Instant::now();
                pose = doll.step();
                steps.push(tick.elapsed().as_nanos());
                if !doll.awake {
                    break;
                }
            }
            assert!(pose.iter().all(valid));
        }
        begin.sort_unstable();
        steps.sort_unstable();
        assert!(steps.len() >= 32 * 15);
        eprintln!(
            "{triangles} triangles; extraction + launch us p50/p95 {}/{}; active tick us p50/p95 {}/{}",
            begin[16] / 1000,
            begin[30] / 1000,
            steps[steps.len() / 2] / 1000,
            steps[steps.len() * 95 / 100] / 1000
        );
        Ok(())
    }

    #[test]
    fn one_wreck_falls_hits_a_wall_and_preserves_attachments() {
        let _serial = crate::rider::SOLVER_TEST.lock().unwrap();
        let mut pose = sample([0.; 3]);
        for joint in &mut pose {
            joint.p[0] += 8192.;
            joint.p[2] += 128.;
        }
        let wall = Some(([8224., 0., 0.], [-2., 0., 0.]));
        let mut doll = Doll::new(&pose, [6000., 0., 0.], 96., wall).unwrap();
        assert!(Doll::new(&pose, [0.; 3], 96., None).is_none());
        let first = doll.step();
        assert!((9. ..11.).contains(&(first[0].p[0] - pose[0].p[0])));
        assert!(first[0].p[2] < pose[0].p[2]);
        for _ in 0..360 {
            let next = doll.step();
            assert!(next.iter().all(valid));
            assert!((95. ..=161.).contains(&next[0].p[2]));
            assert!(next[0].p[0] < 8224.);
            for (child, parent) in CHILDREN {
                let offset = pose[parent].inverse().concat(pose[child]);
                let expected = next[parent].concat(offset);
                for (a, b) in next[child].pos().into_iter().zip(expected.pos()) {
                    assert!((a - b).abs() < 0.01);
                }
            }
        }
        assert!(!doll.awake);
        assert!((96. ..112.).contains(&doll.pose[0].p[2]));
        let settled = doll.pose[0].pos();
        assert_eq!(settled, doll.step()[0].pos());
        drop(doll);

        // Same bounded starting impulse; without the wall the pelvis passes it.
        let mut free = Doll::new(&pose, [600., 0., 0.], 96., None).unwrap();
        assert_eq!(first[0].pos(), free.step()[0].pos());
        for _ in 0..5 {
            free.step();
        }
        assert!(free.pose[0].p[0] > 8224.);
    }
}
