// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Chart, Node, angle, aperture::Passage, heading, steering};
use wosnext::{
    Result, V,
    commands::Input,
    course::Course,
    simulation::{Cmd, Player},
};

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub point: V,
    pub passage: Option<Passage>,
    pub checkpoint: bool,
}
impl Target {
    pub fn from_map(
        chart: &Chart,
        course: &Course,
        (track, stage): (usize, usize),
        checkpoints: usize,
        p: Player,
    ) -> Result<Self> {
        let mut candidates = Vec::new();
        if let Some(name) = course.restart_target(track, stage + 1) {
            for g in &chart.gates {
                // A thin, upright gate facing the approach is more likely a
                // handover than a wide reset floor in the destination room.
                if g.target.eq_ignore_ascii_case(name) {
                    let [x, y, z] = g.extent;
                    let doorway = z >= 64. && x.min(y) <= 32. && x.max(y) >= 64.;
                    candidates.push((doorway, g.centre));
                }
            }
        } else {
            // Stages, ordered checkpoints, then finish. Never aim directly at
            // the end across the map while the clock still needs a split.
            let goals = course.guide_targets(track);
            let i = stage - 1 + checkpoints;
            return goals
                .get(i)
                .into_iter()
                .flatten()
                .copied()
                .map(|point| Self {
                    point,
                    passage: None,
                    checkpoint: i + 1 < goals.len(),
                })
                .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
                .ok_or_else(|| "no estimated goal for this track".into());
        }
        let score = |v: V| {
            let [x, y, z] = std::array::from_fn(|i| v[i] - p.pos[i]);
            (x * x + y * y + z * z).sqrt()
                / (1. + angle(heading(p.pos, v.map(f64::from)) - p.yaw).abs() / 90.)
        };
        candidates
            .into_iter()
            .max_by(|(priority_a, a), (priority_b, b)| {
                priority_a
                    .cmp(priority_b)
                    .then_with(|| score(*a).total_cmp(&score(*b)))
            })
            .map(|(door, v)| {
                let passage = course
                    .restart_target(track, stage)
                    .filter(|_| door)
                    .and_then(|name| Passage::detect(chart, name, p.pos, v));
                Self {
                    point: v,
                    passage,
                    checkpoint: false,
                }
            })
            .ok_or_else(|| "no estimated gate for this stage".into())
    }
    pub fn distance(self, p: Player) -> f32 {
        let [x, y, z] = self.delta(p);
        (x * x + y * y + z * z).sqrt()
    }
    pub fn delta(self, p: Player) -> V {
        std::array::from_fn(|i| self.point[i] - p.pos[i])
    }
}

pub(super) enum Action {
    Aim(V),
    Turn(f32, usize),
    Carve(f32, usize),
    Coast,
    Jump,
}
impl Action {
    pub(super) fn control(&self, p: Player, i: usize) -> Result<Input> {
        let yaw = p.vel[1].atan2(p.vel[0]).to_degrees();
        match *self {
            Self::Aim(v) => steering(p, heading(p.pos, v.map(f64::from)), false, false),
            Self::Jump => steering(p, yaw, true, false),
            Self::Carve(deg, ticks) if i < ticks => wosnext::labsteer::drive(
                p,
                angle(yaw + deg),
                Cmd {
                    forward: 450.,
                    ..Cmd::default()
                },
            ),
            Self::Turn(side, ticks) if i < ticks => steering(p, yaw + side * 90., false, false),
            _ => Input::capture([0., yaw], &Cmd::default()),
        }
    }
}

pub(super) fn menu(n: &Node, chart: &Chart, target: Target) -> Vec<Action> {
    let p = n.state.p;
    let mut actions = vec![Action::Aim(target.point), Action::Coast];
    if let Some(passage) = target.passage {
        actions.push(Action::Aim(passage.aim(p)));
    }
    // A slightly obtuse wish trades some speed for a sharper carve. On
    // narrow takeoffs a pure perpendicular turn often cannot generate lift.
    if p.boarding != 0 && (target.passage.is_some() || target.checkpoint) {
        for sign in [-1., 1.] {
            for hold in [3, 6, 10] {
                actions.push(Action::Carve(sign * 96., hold));
            }
        }
    }
    if p.grounded != 0 {
        actions.push(Action::Jump);
    }
    for ticks in [2, 6, super::HOP] {
        for sign in [-1., 1.] {
            actions.push(Action::Turn(sign, ticks));
        }
    }
    if n.off
        && let Some(id) = n.contact.exit_patch(chart)
    {
        let links = &chart.graph[id];
        for nodes in [&links.surface, &links.near] {
            if let Some(j) = nodes.iter().find(|&&j| {
                let to = chart.atlas.patches[j].centre;
                angle(heading(p.pos, to) - p.vel[1].atan2(p.vel[0]).to_degrees()).abs() < 70.
            }) {
                actions.push(Action::Aim(
                    chart.atlas.patches[*j].centre.map(|v| v as f32),
                ));
            }
        }
    }
    actions
}
