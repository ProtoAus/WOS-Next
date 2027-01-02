// SPDX-License-Identifier: GPL-2.0-or-later
//! Read-only questions for the SurfLab route planner. Never used by the
//! mover, the timer or a replay: an answer here can only reorder a search.
use super::*;

impl Hulls {
    /// Solid world extent. None for legacy hulls, which have no bounding tree.
    pub(crate) fn extent(&self) -> Option<(V, V)> {
        let root = self.nodes.first().filter(|_| self.event_root > 0)?;
        Some((root.bounds.lo, root.bounds.hi))
    }
    /// No brush or flagged trigger comes near a standing rider anywhere in
    /// this box of feet positions. False only means "look closer".
    pub(crate) fn vacant(&self, lo: V, hi: V, avoid: &[bool]) -> bool {
        if self.gold.is_some() {
            return false;
        }
        let hull = Bounds::player(STAND);
        let area = hull.sweep(lo, hi);
        let mut clear = self
            .platforms
            .as_ref()
            .is_none_or(|p| p.vacant(lo, hi, &[]));
        self.query(area, false, |s, _| clear &= s.contents & SOLID == 0);
        if clear {
            self.query(area, true, |s, _| clear &= !flagged(s, avoid));
        }
        clear
    }
    /// A standing rider can move straight from `a` to `b` without meeting a
    /// brush or a flagged trigger. The same point twice asks for clearance.
    pub(crate) fn passes(&self, a: V, b: V, avoid: &[bool]) -> bool {
        let hull = Bounds::player(STAND);
        let hit = self.sweep(a, b, hull.lo, hull.hi, false);
        if hit.stuck || hit.all_solid || hit.time < 1. {
            return false;
        }
        let mut clear = true;
        self.query(hull.sweep(a, b), true, |s, planes| {
            clear &= !flagged(s, avoid) || !crosses(planes, hull, a, b);
        });
        clear
    }
    /// Where a standing rider going from `a` to `b` first touches a brush.
    pub(crate) fn contact(&self, a: V, b: V) -> Option<(V, V)> {
        let hull = Bounds::player(STAND);
        let hit = self.sweep(a, b, hull.lo, hull.hi, false);
        (!hit.stuck && !hit.all_solid && hit.time < 1.)
            .then(|| (add(a, scale(sub(b, a), hit.time)), hit.normal))
    }
    /// Normal of the first surface below and its distance, unless a flagged
    /// trigger comes first.
    pub(crate) fn footing(&self, at: V, depth: f32, avoid: &[bool]) -> Option<(V, f32)> {
        let hull = Bounds::player(STAND);
        let end = add(at, [0., 0., -depth]);
        let hit = self.sweep(at, end, hull.lo, hull.hi, false);
        if hit.stuck || hit.all_solid || hit.time >= 1. {
            return None;
        }
        let stop = add(at, [0., 0., -depth * hit.time]);
        let mut clear = true;
        self.query(hull.sweep(at, stop), true, |s, planes| {
            clear &= !flagged(s, avoid) || !crosses(planes, hull, at, stop);
        });
        clear.then_some((hit.normal, depth * hit.time))
    }
    /// Trigger volumes, for teleports that are part of the route.
    pub(crate) fn volumes(&self) -> impl Iterator<Item = (usize, V, V)> + '_ {
        self.solids
            .iter()
            .filter_map(|s| Some((s.event?, s.bounds.lo, s.bounds.hi)))
    }
}

fn flagged(s: &Solid, avoid: &[bool]) -> bool {
    s.event
        .is_some_and(|i| avoid.get(i).copied().unwrap_or(false))
}

fn crosses(planes: &[Plane], hull: Bounds, a: V, b: V) -> bool {
    let (mut enter, mut leave) = (0f32, 1f32);
    for p in planes {
        let d = p.expanded(hull);
        let (x, y) = (dot(a, p.normal) - d, dot(b, p.normal) - d);
        if x > 0. && y > 0. {
            return false;
        }
        if x > 0. {
            enter = enter.max(x / (x - y));
        } else if y > 0. {
            leave = leave.min(x / (x - y));
        }
    }
    enter <= leave
}
