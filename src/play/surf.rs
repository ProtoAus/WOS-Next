// SPDX-License-Identifier: GPL-2.0-or-later
//! Untimed map backend for the shared Surf mover. Only bounded Rust queries
//! see this geometry; no native map loader, VM or entity interpreter.
use super::{Cmd, Player};
use crate::{
    pack::{Entity, Files, Result, entities, field},
    scene::{V, add, dot, scale, vec},
};
mod body;
mod brush;
mod gold;
mod spawn;
mod triggers;
use body::Body;
use brush::{Builder, Hulls};
use triggers::{Door, Event};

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
fn pose(e: &Entity) -> Option<Player> {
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
    events: Vec<(i32, Event)>,
    touched: Vec<usize>,
    doors: Vec<Door>,
}
impl Surf {
    pub fn read(files: &Files) -> Result<Self> {
        let ents = entities(files)?;
        let legacy = crate::maps::version(files) == 30;
        let (mut hulls, events, doors) = if legacy {
            (
                Hulls::from_gold(gold::Clip::read(files, &ents)?),
                vec![],
                vec![],
            )
        } else {
            let mut builder = Builder::new(files)?;
            builder.model(0, ZERO, None)?;
            let (events, doors) = triggers::read(&ents, &mut builder)?;
            (builder.finish()?, events, doors)
        };
        if !legacy {
            hulls.add_platforms(files, spawn::needs_platforms(&hulls, &ents, &events))?;
        }
        let spawn = spawn::choose(&hulls, &ents, &events, legacy)?;
        eprintln!(
            "local surf: {} trigger models, {} linked doors",
            events.len(),
            doors.len()
        );
        Ok(Self {
            spawn,
            hulls,
            events,
            doors,
            body: Body::new()?,
            carry: ZERO,
            contacts: vec![],
            touched: vec![],
            ramp_normal: ZERO,
        })
    }
    pub fn restart(&mut self) -> Player {
        self.body.reset();
        self.carry = ZERO;
        self.contacts.clear();
        self.touched.clear();
        self.ramp_normal = ZERO;
        self.spawn
    }
    pub fn step(&mut self, p: &mut Player, c: Cmd, before: Option<&mut Player>) -> bool {
        if !(c.dt > 0. && c.dt <= 1.) {
            if let Some(output) = before {
                *output = *p;
            }
            return false;
        }
        let from = p.pos;
        let carry = std::mem::take(&mut self.carry);
        let jumped = self
            .body
            .step(&self.hulls, p, &c, carry, &mut self.ramp_normal);
        if let Some(output) = before {
            *output = *p;
        }
        let height = if p.ducked == 0 { STAND } else { DUCK };
        self.triggers(from, p, height, &c);
        jumped
    }
}
