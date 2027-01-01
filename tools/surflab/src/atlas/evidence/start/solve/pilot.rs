// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Chart, Node, angle, heading, steering};
use wosnext::{
    Result, V,
    commands::Input,
    course::{Course, Zone},
    simulation::{Cmd, Player},
};

#[derive(Clone, Copy)]
pub(super) struct Target(pub V);
impl Target {
    pub fn from_map(
        chart: &Chart,
        course: &Course,
        (track, stage): (usize, usize),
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
            // Each track's start precedes all its other rings, including
            // alternate end polygons. A stage boundary isn't a new track.
            let mut current = 0;
            course.outlines(|kind, bonus, xy, z| {
                if bonus && matches!(kind, Zone::Start) {
                    current += 1;
                }
                if current == track && matches!(kind, Zone::End) && !xy.is_empty() {
                    let avg = |i: usize| xy.iter().map(|p| p[i]).sum::<f32>() / xy.len() as f32;
                    candidates.push((false, [avg(0), avg(1), z[0] + 32.]));
                }
            });
        }
        let score = |v: V| {
            Self(v).distance(p) / (1. + angle(heading(p.pos, v.map(f64::from)) - p.yaw).abs() / 90.)
        };
        candidates
            .into_iter()
            .max_by(|(priority_a, a), (priority_b, b)| {
                priority_a
                    .cmp(priority_b)
                    .then_with(|| score(*a).total_cmp(&score(*b)))
            })
            .map(|(_, v)| Self(v))
            .ok_or_else(|| "no estimated gate for this stage".into())
    }
    pub fn distance(self, p: Player) -> f32 {
        let [x, y, z] = self.delta(p);
        (x * x + y * y + z * z).sqrt()
    }
    pub fn delta(self, p: Player) -> V {
        std::array::from_fn(|i| self.0[i] - p.pos[i])
    }
}

pub(super) enum Action {
    Aim(V),
    Turn(f32, usize),
    Coast,
    Jump,
}
impl Action {
    pub(super) fn control(&self, p: Player, i: usize) -> Result<Input> {
        let yaw = p.vel[1].atan2(p.vel[0]).to_degrees();
        match *self {
            Self::Aim(v) => steering(p, heading(p.pos, v.map(f64::from)), false, false),
            Self::Jump => steering(p, yaw, true, false),
            Self::Turn(side, ticks) if i < ticks => steering(p, yaw + side * 90., false, false),
            _ => Input::capture([0., yaw], &Cmd::default()),
        }
    }
}

pub(super) fn menu(n: &Node, chart: &Chart, target: Target) -> Vec<Action> {
    let p = n.state.p;
    let mut actions = vec![Action::Aim(target.0), Action::Coast];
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
