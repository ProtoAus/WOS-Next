// SPDX-License-Identifier: GPL-2.0-or-later
//! Unranked starts. A zone file can come from another revision of a BSP:
//! neither its coordinates nor the presence of a matching name prove clearance.
use super::{Player, STAND, Surf, V};
use crate::course::Course;

impl Surf {
    pub(crate) fn course_start(
        &self,
        course: &Course,
        points: &[(String, V, V)],
        track: usize,
        stage: usize,
    ) -> Option<Player> {
        let name = course.restart_target(track, stage)?;
        let clear = |pos: V, pitch: f32, yaw: f32| {
            if !pos.iter().all(|x| x.abs() <= 1_048_576.) || !pitch.is_finite() || !yaw.is_finite()
            {
                return None;
            }
            let mut p = Player {
                eye: 64.,
                ..Player::default()
            };
            p.at_destination(pos, pitch.clamp(-89., 89.), yaw % 360.);
            let hit = self.hulls.trace(p.pos, p.pos, STAND);
            (!hit.stuck && !hit.all_solid).then_some(p)
        };
        if let Some((pos, yaw)) = course.restart_position(track, stage)
            && let Some(p) = clear(pos, 0., yaw)
        {
            return Some(p);
        }
        if !name.is_empty()
            && let Some(p) = points
                .iter()
                .filter(|(n, ..)| n.eq_ignore_ascii_case(name))
                .take(8)
                .find_map(|(_, pos, angles)| clear(*pos, angles[0], angles[1]))
        {
            return Some(p);
        }
        // Alternate builds sometimes drop the destination entity. Probe a
        // bounded grid inside the actual polygon, not just its bounding box.
        let (ring, [bottom, top]) = course.start_outline(track, stage)?;
        let (mut lo, mut hi) = (*ring.first()?, *ring.first()?);
        for p in ring {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(p[axis]);
                hi[axis] = hi[axis].max(p[axis]);
            }
        }
        for u in [0.5, 0.25, 0.75] {
            for v in [0.5, 0.25, 0.75] {
                let x = lo[0] + u * (hi[0] - lo[0]);
                let y = lo[1] + v * (hi[1] - lo[1]);
                for z in [bottom, bottom + (top - bottom).min(32.) * 0.5] {
                    if course.start_contains(track, stage, [x, y, z])
                        && let Some(p) = clear([x, y, z], 0., self.spawn.yaw)
                    {
                        return Some(p);
                    }
                }
            }
        }
        None
    }
}
