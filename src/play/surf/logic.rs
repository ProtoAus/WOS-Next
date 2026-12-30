// SPDX-License-Identifier: GPL-2.0-or-later
//! What the triggers of a map with real-time lamps can do: switch and move
//! lamps, drive trains along their tracks, and count what a player collects.
//! Everything is looked up while the map loads. Other outputs do nothing.
use super::*;
use std::{collections::BTreeMap, sync::Arc};

#[cfg(test)]
mod tests;

/// By their place in the map's list of entities.
type Names = BTreeMap<String, Vec<usize>>;
const WAITING: usize = 256;

#[derive(Debug)]
enum Deed {
    /// Nothing given: the other way round.
    Switch(Vec<usize>, Option<bool>),
    Colour(Vec<usize>, V),
    Carry(Vec<usize>),
    Offset(Vec<usize>, V),
    Speed(Vec<usize>, f32),
    Drive(Vec<usize>, bool),
    Put(Vec<usize>, usize),
    Collect,
    Forget,
}
struct Node {
    pos: V,
    next: Option<usize>,
    prev: Option<usize>,
    speed: f32,
}
struct Rails {
    entity: usize,
    /// Where it stands in the map, and whatever moves with it was placed.
    built: V,
    height: f32,
    most: f32,
    start: usize,
    speed: f32,
}
#[derive(Default)]
struct Plan {
    deeds: Vec<(f32, Deed)>,
    nodes: Vec<Node>,
    rails: Vec<Rails>,
    lamps: Vec<Bulb>,
}
#[derive(Clone, Copy, PartialEq)]
enum Holder {
    Nothing,
    Train(usize),
    Player,
}
#[derive(Clone, Copy)]
pub(crate) struct Bulb {
    pub entity: usize,
    pub on: bool,
    pub colour: Option<V>,
    at: V,
    holder: Holder,
}
#[derive(Clone, Copy)]
struct Train {
    node: usize,
    along: f32,
    speed: f32,
    forward: bool,
}
#[derive(Clone, Default)]
pub(crate) struct State {
    time: f64,
    waiting: Vec<(f64, usize)>,
    bulbs: Vec<Bulb>,
    trains: Vec<Train>,
    /// Where they were a tick ago, to draw them in between.
    before: Vec<V>,
    player: V,
    pub collected: u32,
}
#[derive(Default)]
pub(crate) struct Logic {
    plan: Arc<Plan>,
    pub state: State,
}
/// A lamp or a train as it is now.
pub(crate) struct Lit {
    pub entity: usize,
    pub on: bool,
    pub colour: Option<V>,
    pub pos: V,
}

fn lower(e: &Entity, k: &str) -> String {
    field(e, k).to_ascii_lowercase()
}
impl Logic {
    /// Also gives, for each entity, the deeds of its triggers.
    pub fn read(ents: &[Entity]) -> (Self, BTreeMap<usize, Vec<usize>>) {
        let class = |i: usize| field(&ents[i], "classname");
        let is_lamp = |i: usize| matches!(class(i), "light_rt" | "light_rt_spot");
        let mut plan = Plan::default();
        let mut deeds = BTreeMap::new();
        if !(0..ents.len()).any(is_lamp) {
            return (Self::default(), deeds);
        }
        let mut names = Names::new();
        for (i, e) in ents.iter().enumerate() {
            let name = lower(e, "targetname");
            if !name.is_empty() {
                names.entry(name).or_default().push(i);
            }
        }
        let named = |name: &str| {
            names
                .get(&name.to_ascii_lowercase())
                .map_or(&[][..], Vec::as_slice)
        };
        let mut node_of = BTreeMap::new();
        for (i, e) in ents.iter().enumerate() {
            if class(i) == "path_track"
                && let Some(pos) = vector(e, "origin")
            {
                node_of.insert(i, plan.nodes.len());
                plan.nodes.push(Node {
                    pos,
                    next: None,
                    prev: None,
                    speed: number(e, "speed").unwrap_or(0.),
                });
            }
        }
        let node = |name: &str| named(name).iter().find_map(|i| node_of.get(i)).copied();
        for (i, &at) in &node_of {
            if let Some(next) = node(field(&ents[*i], "target")).filter(|&n| n != at) {
                plan.nodes[at].next = Some(next);
                plan.nodes[next].prev = Some(at);
            }
        }
        for (i, e) in ents.iter().enumerate() {
            if class(i) == "func_tracktrain"
                && let Some(start) = node(field(e, "target"))
                && let Some(built) = vector(e, "origin")
            {
                plan.rails.push(Rails {
                    entity: i,
                    built,
                    height: number(e, "height").unwrap_or(0.),
                    most: number(e, "startspeed").unwrap_or(100.).max(0.),
                    start,
                    speed: number(e, "speed").unwrap_or(0.),
                });
            }
        }
        let trains = |name: &str| -> Vec<usize> {
            (0..plan.rails.len())
                .filter(|&t| named(name).contains(&plan.rails[t].entity))
                .collect()
        };
        for (i, e) in ents.iter().enumerate().filter(|(i, _)| is_lamp(*i)) {
            let Some(pos) = vector(e, "origin") else {
                continue;
            };
            let holder = trains(field(e, "parentname")).first().copied();
            plan.lamps.push(Bulb {
                entity: i,
                on: number(e, "spawnflags").unwrap_or(0.) as u32 & 1 == 0,
                colour: None,
                at: holder.map_or(pos, |t| sub(pos, plan.rails[t].built)),
                holder: holder.map_or(Holder::Nothing, Holder::Train),
            });
        }
        let lamps = |name: &str| -> Vec<usize> {
            (0..plan.lamps.len())
                .filter(|&l| named(name).contains(&plan.lamps[l].entity))
                .collect()
        };
        for (i, e) in ents.iter().enumerate() {
            if !matches!(class(i), "trigger_multiple" | "trigger_once") {
                continue;
            }
            for (key, value) in e.iter() {
                if !key.eq_ignore_ascii_case("OnStartTouch")
                    && !key.eq_ignore_ascii_case("OnTrigger")
                {
                    continue;
                }
                let mut part = value.split(['\u{1b}', ',']);
                let mut next = || part.next().unwrap_or("").trim();
                let (to, what, with, delay) = (next(), next(), next(), next());
                let what = what.to_ascii_lowercase();
                let player = ["!activator", "!player"]
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(to));
                let amount = with.parse::<f32>().ok().filter(|x| x.is_finite());
                let deed = match what.as_str() {
                    "addcollectible" if player => Deed::Collect,
                    "clearcollectibles" if player => Deed::Forget,
                    "turnon" => Deed::Switch(lamps(to), Some(true)),
                    "turnoff" => Deed::Switch(lamps(to), Some(false)),
                    "toggle" => Deed::Switch(lamps(to), None),
                    "setlightcolor" => match vec(with) {
                        Ok(c) => Deed::Colour(lamps(to), c.map(|x| (x / 255.).clamp(0., 1.))),
                        Err(_) => continue,
                    },
                    "setparent" if with.eq_ignore_ascii_case("!activator") => {
                        Deed::Carry(lamps(to))
                    }
                    "setlocalorigin" => match vec(with) {
                        Ok(at) if at.iter().all(|x| x.abs() < 1e6) => Deed::Offset(lamps(to), at),
                        _ => continue,
                    },
                    "setspeed" => Deed::Speed(trains(to), amount.unwrap_or(0.).clamp(0., 1.)),
                    "startforward" => Deed::Drive(trains(to), true),
                    "startbackward" => Deed::Drive(trains(to), false),
                    "teleporttopathnode" => match node(with) {
                        Some(n) => Deed::Put(trains(to), n),
                        None => continue,
                    },
                    _ => continue,
                };
                let nobody = match &deed {
                    Deed::Switch(who, _)
                    | Deed::Colour(who, _)
                    | Deed::Carry(who)
                    | Deed::Offset(who, _)
                    | Deed::Speed(who, _)
                    | Deed::Drive(who, _)
                    | Deed::Put(who, _) => who.is_empty(),
                    _ => false,
                };
                if !nobody {
                    let delay = delay.parse::<f32>().unwrap_or(0.).clamp(0., 3600.);
                    deeds
                        .entry(i)
                        .or_insert_with(Vec::new)
                        .push(plan.deeds.len());
                    plan.deeds.push((delay, deed));
                }
            }
        }
        let mut logic = Self {
            plan: Arc::new(plan),
            state: State::default(),
        };
        logic.restart();
        (logic, deeds)
    }
    /// Brushes that a train carries, by entity, and which train.
    pub fn riders(&self, ents: &[Entity]) -> Vec<(usize, usize)> {
        let mut out = vec![];
        for r in &self.plan.rails {
            let name = field(&ents[r.entity], "targetname");
            for (i, e) in ents.iter().enumerate() {
                if !name.is_empty()
                    && field(e, "parentname").eq_ignore_ascii_case(name)
                    && matches!(field(e, "classname"), "func_brush" | "func_wall")
                {
                    out.push((i, r.entity));
                }
            }
        }
        out
    }
    pub fn restart(&mut self) {
        let plan = &self.plan;
        self.state = State {
            bulbs: plan.lamps.clone(),
            trains: plan
                .rails
                .iter()
                .map(|r| Train {
                    node: r.start,
                    along: 0.,
                    speed: r.speed,
                    forward: true,
                })
                .collect(),
            ..Default::default()
        };
        self.state.before = self.places().collect();
    }
    /// Someone stepped into a trigger with these deeds.
    pub fn touch(&mut self, deeds: &[usize]) {
        for &d in deeds {
            if self.state.waiting.len() < WAITING {
                let at = self.state.time + f64::from(self.plan.deeds[d].0);
                self.state.waiting.push((at, d));
            }
        }
    }
    fn places(&self) -> impl Iterator<Item = V> {
        let trains = self.state.trains.iter().zip(&self.plan.rails);
        trains.map(|(t, r)| {
            let nodes = &self.plan.nodes;
            let from = nodes[t.node].pos;
            let mut p = from;
            if let Some(next) = nodes[t.node].next
                && t.along > 0.
            {
                let way = sub(nodes[next].pos, from);
                p = add(from, scale(way, t.along / dot(way, way).sqrt()));
            }
            p[2] += r.height;
            p
        })
    }
    pub fn tick(&mut self, dt: f32, player: V) {
        if self.plan.lamps.is_empty() {
            return;
        }
        self.state.before.clear();
        let places: Vec<V> = self.places().collect();
        self.state.before.extend(&places);
        self.state.player = player;
        self.state.time += f64::from(dt);
        let now = self.state.time;
        // In the order in which they fall due, then as the map lists them.
        while let Some(i) = (0..self.state.waiting.len())
            .filter(|&i| self.state.waiting[i].0 <= now)
            .min_by(|&a, &b| self.state.waiting[a].0.total_cmp(&self.state.waiting[b].0))
        {
            let (_, deed) = self.state.waiting.remove(i);
            self.perform(deed, &places);
        }
        for (t, r) in self.state.trains.iter_mut().zip(&self.plan.rails) {
            t.roll(&self.plan.nodes, r.most, dt);
        }
    }
    fn perform(&mut self, deed: usize, places: &[V]) {
        let plan = Arc::clone(&self.plan);
        let s = &mut self.state;
        match &plan.deeds[deed].1 {
            Deed::Switch(who, on) => {
                for &l in who {
                    s.bulbs[l].on = on.unwrap_or(!s.bulbs[l].on);
                }
            }
            Deed::Colour(who, colour) => {
                for &l in who {
                    s.bulbs[l].colour = Some(*colour);
                }
            }
            Deed::Carry(who) => {
                for &l in who {
                    let b = &mut s.bulbs[l];
                    let at = match b.holder {
                        Holder::Nothing => b.at,
                        Holder::Train(t) => add(places[t], b.at),
                        Holder::Player => continue,
                    };
                    b.at = sub(at, s.player);
                    b.holder = Holder::Player;
                }
            }
            Deed::Offset(who, at) => {
                for &l in who {
                    s.bulbs[l].at = *at;
                }
            }
            Deed::Speed(who, part) => {
                for &t in who {
                    s.trains[t].speed = part * plan.rails[t].most;
                }
            }
            Deed::Drive(who, forward) => {
                for &t in who {
                    s.trains[t].forward = *forward;
                    s.trains[t].speed = plan.rails[t].most;
                }
            }
            Deed::Put(who, node) => {
                for &t in who {
                    s.trains[t].node = *node;
                    s.trains[t].along = 0.;
                }
            }
            Deed::Collect => s.collected += 1,
            Deed::Forget => s.collected = 0,
        }
    }
    /// How far each train is from where the map has it, part of a tick ago.
    pub fn trains(&self, part: f32) -> impl Iterator<Item = (usize, V)> {
        self.places()
            .zip(&self.state.before)
            .zip(&self.plan.rails)
            .map(move |((now, old), r)| {
                let step = sub(now, *old);
                // Put somewhere else, not driven there.
                let back = if dot(step, step) > 128. * 128. {
                    ZERO
                } else {
                    scale(step, part - 1.)
                };
                (r.entity, sub(add(now, back), r.built))
            })
    }
    pub fn lamps(&self, part: f32, player: V) -> impl Iterator<Item = Lit> {
        let trains: Vec<V> = self
            .trains(part)
            .zip(&self.plan.rails)
            .map(|((_, shift), r)| add(shift, r.built))
            .collect();
        self.state.bulbs.iter().map(move |b| Lit {
            entity: b.entity,
            on: b.on,
            colour: b.colour,
            pos: match b.holder {
                Holder::Nothing => b.at,
                Holder::Train(t) => add(trains[t], b.at),
                Holder::Player => add(player, b.at),
            },
        })
    }
}
impl Train {
    fn roll(&mut self, nodes: &[Node], most: f32, dt: f32) {
        let mut left = self.speed * dt;
        // A few nodes at most in one tick, also where they stand close.
        for _ in 0..16 {
            if left <= 0. {
                return;
            }
            let length = |a: usize, b: usize| {
                let way = sub(nodes[b].pos, nodes[a].pos);
                dot(way, way).sqrt()
            };
            let reached;
            if self.forward {
                let Some(next) = nodes[self.node].next else {
                    self.speed = 0.;
                    return;
                };
                let rest = length(self.node, next) - self.along;
                if left < rest {
                    self.along += left;
                    return;
                }
                left -= rest;
                self.node = next;
                self.along = 0.;
                reached = next;
            } else {
                if left < self.along {
                    self.along -= left;
                    return;
                }
                left -= self.along;
                self.along = 0.;
                reached = self.node;
                let Some(prev) = nodes[self.node].prev else {
                    self.speed = 0.;
                    return;
                };
                self.along = length(prev, self.node);
                self.node = prev;
            }
            if nodes[reached].speed > 0. {
                self.speed = nodes[reached].speed.min(most.max(nodes[reached].speed));
            }
        }
    }
}
