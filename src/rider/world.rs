// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Batch, Instance, hit,
    playback::{self, PlayerMotion},
    rig,
};
use crate::scene::{V, add, dot, scale};
use surf_rooms::Ghost;

/// One slot per active membership. Never index a palette by a network ID.
#[derive(Default)]
pub struct Actors {
    animated: Vec<(u32, PlayerMotion)>,
}
impl Actors {
    pub fn retain(&mut self, ghosts: &[(V, Ghost)]) {
        if self.animated.len() != ghosts.len()
            || !ghosts
                .iter()
                .zip(&self.animated)
                .all(|((_, g), (id, _))| g.id == *id)
        {
            self.animated
                .retain(|(id, _)| ghosts.iter().any(|(_, g)| g.id == *id));
        }
    }
    pub fn add(
        &mut self,
        out: &mut Batch,
        ghost: Ghost,
        near: bool,
        t: f32,
        surf: Option<&crate::play::surf::Hulls>,
    ) -> Option<super::Skid> {
        let mut instance = Instance::world(ghost);
        instance.light(ghost.alpha, playback::aperture(t, ghost.id));
        if !near {
            out.instances.push(instance);
            return None;
        }
        let pos = match self.animated.iter().position(|&(id, _)| id == ghost.id) {
            Some(i) => i,
            None => {
                let i = self.animated.len();
                self.animated.push((ghost.id, Default::default()));
                i
            }
        };
        let actor = &mut self.animated[pos].1;
        let pose = actor.sample(ghost, instance, t, surf);
        out.push(instance, pose, ghost.gear);
        super::Skid::world(
            actor.scrape?,
            ghost.pose.feet,
            (instance.motion[3], instance.origin[3]),
            ghost.velocity,
            ghost.alpha,
            ghost.id,
        )
    }
}
impl Batch {
    /// Local crosshair / inspection query. Deliberately not damage authority.
    pub fn probe(&self, o: V, d: V, max: f32, precise: bool) -> Option<hit::Hit> {
        let mut limit = max;
        let mut best = None;
        for r in &self.instances {
            // Arena props have no bones (and no gameplay hit surface).
            if r.paint[3] < 0. || r.motion[0] < 0. && r.motion[2] as u8 & super::HANDS != 0 {
                continue;
            }
            let [x, y, z, c] = r.origin;
            let [a, b, f, s] = r.motion;
            let delta = add([x, y, z + 34.], scale(o, -1.));
            let closest = add(delta, scale(d, -dot(d, delta).clamp(0., limit)));
            if dot(closest, closest) > 58. * 58. {
                continue;
            }
            let rotate = |v: V| [c * v[0] + s * v[1], c * v[1] - s * v[0], v[2]];
            let raw;
            let body = if a < 0. {
                &self.palettes[b as usize].body
            } else {
                raw = rig::sample([a, b, f]);
                &raw
            };
            if let Some(mut v) = hit::trace(
                body,
                rotate([o[0] - x, o[1] - y, o[2] - z]),
                rotate(d),
                limit,
                precise,
            ) {
                let [u, vv, w] = v.normal;
                v.normal = [c * u - s * vv, s * u + c * vv, w];
                limit = v.distance;
                best = Some(v);
            }
        }
        best
    }
}
#[test]
fn probe_obeys_depth_and_nearest_across_batches() {
    let mut batch = Batch::default();
    let pose = rig::sample([0.; 3]);
    for (x, gear) in [(500., 0), (100., 0), (300., 1)] {
        let r = Instance::new([x, 0., 0.], (0., -1.), [0.; 3], [0; 2], 1.);
        batch.push(r, pose, gear);
    }
    assert_eq!(batch.equipped, 1);
    assert_eq!(batch.instances[0].motion[1], 2.);
    for exact in [false, true] {
        let cast = |max| batch.probe([0., 0., 62.], [1., 0., 0.], max, exact);
        assert!(cast(86.).is_none());
        let hit = cast(900.).unwrap();
        assert_eq!(hit.bone, 10);
        assert!(hit.distance < 100.);
    }
}
