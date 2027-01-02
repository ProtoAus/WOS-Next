// SPDX-License-Identifier: GPL-2.0-or-later
//! Local map backend for the shared Surf mover. Only bounded Rust queries
//! see this geometry; no native map loader, VM or entity interpreter.
use super::{Cmd, Player};
use crate::{
    pack::{Entity, Files, Result, entities, field},
    scene::{V, add, dot, scale, vec},
};
mod body;
mod brush;
mod gold;
pub(crate) mod logic;
mod names;
mod spawn;
mod start;
mod triggers;
use body::Body;
use brush::Builder;
pub(crate) use brush::Hulls;
pub(crate) use logic::Logic;
use triggers::{Door, Event, Trigger};

const ZERO: V = [0.; 3];
// Feet-based extents for spawn and trigger checks. The solver supplies its
// exact bounds (including quarter-hull floor probes) for every movement trace.
const STAND: f32 = 62.;
const DUCK: f32 = 45.;
fn sub(a: V, b: V) -> V {
    add(a, scale(b, -1.))
}
fn number(e: &Entity, k: &str) -> Option<f32> {
    field(e, k)
        .parse::<f32>()
        .ok()
        .filter(|x| x.abs() <= 1_048_576.)
}
fn vector(e: &Entity, k: &str) -> Option<V> {
    vec(field(e, k))
        .ok()
        .filter(|v| v.iter().all(|x| x.abs() <= 1_048_576.))
}
pub(crate) fn pose(e: &Entity) -> Option<Player> {
    let angles = vector(e, "angles").unwrap_or([0., number(e, "angle").unwrap_or(0.), 0.]);
    Some(Player {
        pos: vector(e, "origin")?,
        pitch: angles[0].clamp(-89., 89.),
        yaw: angles[1] % 360.,
        eye: 64.,
        ..Default::default()
    })
}

pub(crate) struct Surf {
    pub spawn: Player,
    pub contacts: Vec<i32>,
    pub ramp_normal: V,
    body: Body,
    carry: V,
    hulls: Hulls,
    events: Vec<Trigger>,
    touched: Vec<usize>,
    /// Touched a tick ago.
    left: Vec<usize>,
    /// The last progress trigger someone stepped in.
    progress: Option<usize>,
    /// Touched down in this tick.
    landed: bool,
    names: names::Names,
    pub logic: Logic,
    doors: Vec<Door>,
}
/// Everything a tick changes here, for an exact practice save.
pub(crate) struct Moment {
    body: Body,
    carry: V,
    contacts: Vec<i32>,
    touched: Vec<usize>,
    ramp_normal: V,
    progress: Option<usize>,
    names: names::State,
    logic: logic::State,
}
/// A teleport that leads somewhere new: trigger box and exit.
pub(crate) struct Warp {
    pub lo: V,
    pub hi: V,
    pub to: V,
}
/// Brushes and triggers at rest, for planning on another thread while the
/// mover works on its own copy. Never steps a player.
pub(crate) struct Chart {
    pub hulls: Hulls,
    events: Vec<Trigger>,
}
impl Chart {
    pub fn read(files: &Files) -> Result<Self> {
        let (hulls, _, events, _) = Surf::geometry(files, &entities(files)?, true)?;
        Ok(Self { hulls, events })
    }
    /// Whether each trigger only throws the rider back (`lost`), and where
    /// the other teleports lead.
    pub fn warps(&self, lost: impl Fn(V) -> bool) -> (Vec<bool>, Vec<Warp>) {
        // Nobody can plan with what a name will be by then.
        let named = |i: usize| self.events[i].need.as_ref().is_some_and(|f| f.newer());
        let exit = |i: usize| match &self.events[i].event {
            _ if named(i) => None,
            Event::Teleport { dest, landmark, .. } => Some((dest.pos, *landmark)),
            _ => None,
        };
        let avoid: Vec<_> = (0..self.events.len())
            .map(|i| exit(i).is_some_and(|(to, mark)| mark.is_none() && lost(to)))
            .collect();
        let warps = self
            .hulls
            .volumes()
            .filter(|&(i, ..)| !avoid[i])
            .filter_map(|(i, lo, hi)| {
                let (to, mark) = exit(i)?;
                // A seam keeps the offset from its landmark.
                let centre = scale(add(lo, hi), 0.5);
                let to = mark.map_or(to, |m| add(to, sub(centre, m)));
                Some(Warp { lo, hi, to })
            })
            .collect();
        (avoid, warps)
    }
}
impl Hulls {
    /// Read-only presentation probe. Never feeds contacts into the mover.
    pub(crate) fn visual_contact(&self, a: V, b: V) -> Option<(V, V)> {
        let hit = self.sweep(a, b, ZERO, ZERO, false);
        if hit.stuck || hit.all_solid {
            return Some((a, ZERO));
        }
        (hit.time < 1.).then(|| (add(a, scale(sub(b, a), hit.time)), hit.normal))
    }
}
impl super::Game {
    pub(crate) fn scenery(&self) -> Option<&Hulls> {
        if let Some(map) = &self.surf {
            return Some(&map.hulls);
        }
        self.crash_map.as_deref()
    }
}
impl Hulls {
    pub(crate) fn rider_support(&self, at: V) -> Option<(V, V)> {
        // Fallback at edges, on very steep faces and pre-expanded GoldSrc
        // hulls. Use just a foot slab instead of a full standing clearance.
        let a = add(at, [0., 0., 4.]);
        let b = add(at, [0., 0., -5.]);
        let h = self.sweep(a, b, [-16., -16., 0.], [16., 16., 2.], false);
        if h.stuck || h.time >= 1. || h.normal[2] < 0.12 {
            return None;
        }
        let n = h.normal;
        let d = 16. * (n[0].abs() + n[1].abs());
        Some((add(add(a, scale(sub(b, a), h.time)), scale(n, -d)), n))
    }
}
impl Surf {
    pub(crate) fn guide_gates(&self) -> impl Iterator<Item = (V, V)> + '_ {
        self.hulls
            .gates()
            .filter_map(|(index, center)| match &self.events.get(index)?.event {
                Event::Teleport {
                    dest,
                    landmark: None,
                    ..
                } => Some((center, dest.pos)),
                _ => None,
            })
    }
    #[allow(dead_code)]
    pub(crate) fn clear_spawn(&self, pos: V) -> bool {
        let h = self
            .hulls
            .sweep(pos, pos, [-16., -16., 0.], [16., 16., 72.], true);
        !h.stuck && !h.all_solid
    }
    pub fn moment(&self) -> Result<Moment> {
        let mut body = Body::new()?;
        body.copy(&self.body);
        Ok(Moment {
            body,
            carry: self.carry,
            contacts: self.contacts.clone(),
            touched: self.touched.clone(),
            ramp_normal: self.ramp_normal,
            progress: self.progress,
            names: self.names.state.clone(),
            logic: self.logic.state.clone(),
        })
    }
    #[cfg(any(feature = "checker", all(test, feature = "rooms")))]
    pub(crate) fn arena_read(&self) -> [f32; 14] {
        self.body.arena_read()
    }
    #[cfg(feature = "rooms")]
    pub(crate) fn arena_restore(&mut self, p: &Player, data: &[f32; 14]) {
        self.pose(p);
        if !self.body.arena_restore(data) {
            self.body.pose(p);
        }
    }
    /// Reuse a saved mover in a server seat.
    /// The immutable BSP and collision trees stay in the map, never in a seat.
    #[allow(dead_code)]
    pub(crate) fn save_into(&self, m: &mut Moment) {
        m.body.copy(&self.body);
        m.carry = self.carry;
        m.contacts.clone_from(&self.contacts);
        m.touched.clone_from(&self.touched);
        m.ramp_normal = self.ramp_normal;
        m.progress = self.progress;
        m.names.clone_from(&self.names.state);
        m.logic.clone_from(&self.logic.state);
    }
    #[allow(dead_code)]
    pub(crate) fn projectile(&self, from: V, to: V, radius: f32) -> Option<(f32, V)> {
        let h = self.hulls.sweep(from, to, [-radius; 3], [radius; 3], false);
        if h.stuck || h.all_solid {
            return Some((0., h.normal));
        }
        (h.time < 1.).then_some((h.time, h.normal))
    }
    pub fn resume(&mut self, m: &Moment) {
        self.body.copy(&m.body);
        self.carry = m.carry;
        self.contacts.clone_from(&m.contacts);
        self.touched.clone_from(&m.touched);
        self.ramp_normal = m.ramp_normal;
        self.progress = m.progress;
        self.names.state.clone_from(&m.names);
        self.logic.state.clone_from(&m.logic);
        self.hulls.ride(self.logic.trains(1.));
    }
    /// Someone else's pose: no events pending, nothing touched yet.
    pub fn pose(&mut self, p: &Player) {
        self.restart();
        self.body.pose(p);
    }
    // Native practice still uses the pinned native mover. Only the cosmetic
    // query tree is retained from this independent read of the same snapshot.
    pub(crate) fn scenery(files: &Files) -> Result<Box<Hulls>> {
        let (hulls, ..) = Self::geometry(files, &entities(files)?, false)?;
        Ok(Box::new(hulls))
    }
    fn geometry(
        files: &Files,
        ents: &[Entity],
        slabs: bool,
    ) -> Result<(Hulls, (Logic, names::Names), Vec<Trigger>, Vec<Door>)> {
        let legacy = crate::maps::version(files) == 30;
        let (logic, mut deeds) = Logic::read(ents);
        let surfaces = if legacy {
            Default::default()
        } else {
            crate::material::Footings::compile(files)
        };
        let (mut hulls, names, events, doors) = if legacy {
            (
                Hulls::from_gold(gold::Clip::read(files, ents)?),
                names::Names::default(),
                vec![],
                vec![],
            )
        } else {
            let mut builder = Builder::new(files, &surfaces)?;
            builder.model(0, ZERO, None)?;
            let riders = logic.riders(ents);
            let moving: Vec<_> = riders.iter().map(|r| r.0).collect();
            let mut names = names::Reader::new(ents)?;
            let (events, doors) =
                triggers::read(ents, &mut builder, &mut deeds, &mut names, &moving)?;
            builder.props();
            if slabs {
                builder.slabs()?;
            }
            let mut hulls = builder.finish()?;
            for (at, train) in riders {
                hulls.add_rider(files, &ents[at], train, &surfaces)?;
            }
            hulls.ride(logic.trains(1.));
            (hulls, names.finish(), events, doors)
        };
        if !legacy {
            hulls.add_platforms(
                files,
                spawn::needs_platforms(&hulls, ents, &events),
                slabs,
                &surfaces,
            )?;
        }
        Ok((hulls, (logic, names), events, doors))
    }
    pub fn read(files: &Files) -> Result<Self> {
        Self::build(files, true)
    }
    /// Terrain as floors that only hold from above, as it was until
    /// v0.1.0-alpha.7. Only to judge recordings from that time.
    #[cfg_attr(not(any(local_replay_only, test)), allow(dead_code))]
    pub(crate) fn read_thin(files: &Files) -> Result<Self> {
        Self::build(files, false)
    }
    fn build(files: &Files, slabs: bool) -> Result<Self> {
        let ents = entities(files)?;
        let (hulls, (logic, names), events, doors) = Self::geometry(files, &ents, slabs)?;
        let spawn = spawn::choose(&hulls, &ents, &events, crate::maps::version(files) == 30)?;
        eprintln!(
            "local surf: {} trigger models, {} linked doors",
            events.len(),
            doors.len()
        );
        let mut surf = Self {
            spawn,
            hulls,
            events,
            doors,
            body: Body::new()?,
            carry: ZERO,
            contacts: vec![],
            touched: vec![],
            left: vec![],
            progress: None,
            landed: false,
            names,
            logic,
            ramp_normal: ZERO,
        };
        if !surf.names.is_empty()
            && let Some(p) = spawn::first(&ents)
        {
            surf.names.first = surf.named_at(p);
        }
        Ok(surf)
    }
    /// The name of whoever comes into the map here and waits for two seconds.
    /// The game puts its player right at the start of a run, but the map may
    /// have called them something on their way there.
    fn named_at(&mut self, mut p: Player) -> usize {
        self.restart();
        for _ in 0..134 {
            self.step(&mut p, Cmd::native_defaults(), None);
        }
        let name = self.names.state.name;
        self.restart();
        name
    }
    /// Somebody was here for a tick: the map may call them something now.
    #[cfg(any(local_replay_only, test))]
    pub(super) fn seen(&mut self, mut p: Player, dt: f32) {
        let height = if p.ducked == 0 { STAND } else { DUCK };
        let c = Cmd {
            dt,
            ..Cmd::native_defaults()
        };
        self.triggers(p.pos, &mut p, height, &c);
        self.names.tick(dt, self.logic.state.collected);
        self.carry = ZERO;
    }
    pub fn restart(&mut self) -> Player {
        self.body.reset();
        self.carry = ZERO;
        self.contacts.clear();
        self.touched.clear();
        self.ramp_normal = ZERO;
        self.progress = None;
        self.names.restart();
        self.logic.restart();
        self.hulls.ride(self.logic.trains(1.));
        self.spawn
    }
    pub fn step(&mut self, p: &mut Player, c: Cmd, before: Option<&mut Player>) -> bool {
        if !(c.dt > 0. && c.dt <= 1.) {
            if let Some(output) = before {
                *output = *p;
            }
            return false;
        }
        let (from, grounded) = (p.pos, p.grounded);
        let carry = std::mem::take(&mut self.carry);
        let jumped = self
            .body
            .step(&self.hulls, p, &c, carry, &mut self.ramp_normal);
        if let Some(output) = before {
            *output = *p;
        }
        let height = if p.ducked == 0 { STAND } else { DUCK };
        self.landed = grounded == 0 && p.grounded != 0;
        self.triggers(from, p, height, &c);
        self.names.tick(c.dt, self.logic.state.collected);
        self.logic.tick(c.dt, p.pos);
        self.hulls.position_trains(self.logic.trains(1.), true);
        jumped
    }
}
