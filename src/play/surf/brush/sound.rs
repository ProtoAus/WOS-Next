// SPDX-License-Identifier: GPL-2.0-or-later
//! Short read-only contact probes against the existing collision BVH. No
//! render faces, map assets, allocation or native mover state on this path.
use super::*;

// Shared by all passes of one probe, including platform and train trees.
// Exhaustion is a cosmetic miss, never a reason to change a physics result.
pub(super) const WORK: usize = 2048;
const FEET: Bounds = Bounds {
    lo: [-16., -16., 0.],
    hi: [16., 16., 2.],
};
const POINT: Bounds = Bounds { lo: ZERO, hi: ZERO };

impl Hulls {
    fn water(&self, pos: V, work: &mut Budget<true>) -> bool {
        let mut wet = false;
        self.visit(Bounds { lo: pos, hi: pos }, false, work, |b, planes| {
            if b.contents & (WATER | SLIME) != 0
                && planes.iter().all(|p| dot(pos, p.normal) <= p.dist)
            {
                wet = true;
            }
        });
        wet
    }

    pub(crate) fn foot_sound(&self, p: &Player) -> Footing {
        self.floor_material(p, &mut Budget(WORK))
    }

    pub(super) fn floor_material(&self, p: &Player, work: &mut Budget<true>) -> Footing {
        let at = |z| add(p.pos, [0., 0., z]);
        if self.water(at(1.), work) {
            let waist = self.water(at(if p.ducked != 0 { DUCK } else { STAND } * 0.5), work);
            return if work.0 == 0 {
                Footing::default()
            } else if waist {
                Footing::Wade
            } else {
                Footing::Slosh
            };
        }
        // The centre decides on a level seam. If the centre is hanging over
        // a drop, compare the whole footprint to avoid selecting a lower floor.
        let mut support = |hull| {
            let h = self.sweep_with(at(2.), at(-4.), hull, false, work);
            (h.contact <= 1. && h.normal[2] >= 0.7).then_some(h)
        };
        let centre = support(POINT);
        if let Some(h) = &centre
            && h.contact * 6. <= 2. + 2. * EPS
        {
            return h.sound;
        }
        let slab = support(FEET);
        if work.0 == 0 {
            return Footing::default();
        }
        match (centre, slab) {
            (Some(c), Some(s)) if s.contact < c.contact => s.sound,
            (Some(c), _) => c.sound,
            (_, Some(s)) => s.sound,
            _ => Footing::default(),
        }
    }

    pub(crate) fn ramp_sound(&self, p: &Player, normal: V) -> Option<Footing> {
        let mut slab = FEET;
        if normal[2] < 0. {
            let height = if p.ducked != 0 { DUCK } else { STAND };
            slab.hi[2] = height;
            slab.lo[2] = height - 2.;
        }
        let pos = p.pos;
        let h = self.sweep_with(
            add(pos, scale(normal, 2.)),
            add(pos, scale(normal, -6.)),
            slab,
            false,
            &mut Budget::<true>(WORK),
        );
        (h.contact <= 1. && dot(h.normal, normal) > 0.8).then_some(h.sound)
    }

    pub(crate) fn impact_sound(&self, a: &Player, b: &Player, dt: f32) -> Footing {
        let mut work = Budget::<true>(WORK);
        let mut hull = Bounds::player(if b.ducked != 0 { DUCK } else { STAND });
        // Don't let a floor snap steal a simultaneous wall stop.
        hull.lo[2] = 1.;
        let loss = sub(a.vel, b.vel);
        let toward = scale(loss, 1. / dot(loss, loss).sqrt().max(1.));
        for (start, end) in [
            (a.pos, add(a.pos, scale(a.vel, dt))),
            (b.pos, add(b.pos, scale(toward, 5.))),
        ] {
            let h = self.sweep_with(start, end, hull, false, &mut work);
            if h.contact <= 1. && h.normal[2] < 0.7 && dot(toward, h.normal) < -0.2 {
                return h.sound;
            }
        }
        Footing::default()
    }
}
