// SPDX-License-Identifier: GPL-2.0-or-later
//! Blindly associate individual ticks first, then evaluate the frozen graph.
mod flight;
mod start;
mod stream;
use super::{Atlas, Links, dot, unit_or_zero};
use crate::{adviser::Ride, sim::Guide};
use std::collections::{BTreeMap, BTreeSet};
use wosnext::{Result, V, simulation::Player};
#[derive(Clone, Copy, Debug, PartialEq)]
enum Id {
    Missing,
    Tied,
    Patch(usize),
}
impl Atlas {
    fn identify(&self, p: &Player, n: V) -> Id {
        if p.boarding == 0 || !(0.1..0.7).contains(&n[2]) {
            return Id::Missing;
        }
        let n = unit_or_zero(n.map(f64::from));
        let feet = p.pos.map(f64::from);
        let mut costs = BTreeMap::<usize, f64>::new();
        for (i, face) in self.faces.iter().enumerate() {
            if dot(n, face.plane.n) < 0.9998 {
                continue;
            }
            if let Some(error) = face.contact_error(feet) {
                let best = costs.entry(self.owner[i]).or_insert(error);
                *best = error.min(*best);
            }
        }
        let Some((&id, &score)) = costs.iter().min_by(|a, b| a.1.total_cmp(b.1)) else {
            return Id::Missing;
        };
        if costs.iter().any(|(&j, &v)| j != id && v - score <= 0.25) {
            Id::Tied
        } else {
            Id::Patch(id)
        }
    }
}
fn vote(samples: &[Id]) -> Id {
    let mut counts = BTreeMap::new();
    for &sample in samples {
        if let Id::Patch(node) = sample {
            *counts.entry(node).or_insert(0usize) += 1;
        }
    }
    if let Some((&node, &best)) = counts.iter().max_by_key(|&(_, n)| n)
        && best >= 3
        && 2 * best > samples.len()
    {
        return Id::Patch(node);
    }
    if counts.len() > 1 || samples.contains(&Id::Tied) {
        Id::Tied
    } else {
        Id::Missing
    }
}
// A turn can cross many small brush facets. Label the endpoints separately,
// requiring two local votes. Never replace an unknown endpoint by a distant one.
fn endpoint(samples: &[Id], entry: bool) -> Id {
    let mut last = None;
    let mut tied = false;
    for k in 0..samples.len().min(4) {
        let id = if entry {
            samples[k]
        } else {
            samples[samples.len() - 1 - k]
        };
        match id {
            Id::Patch(i) if last == Some(i) => return id,
            Id::Patch(i) => {
                tied |= last.is_some();
                last = Some(i);
            }
            Id::Tied => {
                tied = true;
                last = None;
            }
            Id::Missing => last = None,
        }
    }
    if tied { Id::Tied } else { Id::Missing }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Break {
    Teleport,
    Ground,
    Intervening,
}
fn transfer(frames: &[Player], a: &Ride, b: &Ride) -> Option<Break> {
    let span = &frames[a.off..b.board];
    if frames[a.off - 1].teleports != frames[b.board].teleports {
        Some(Break::Teleport)
    } else if span.iter().any(|p| p.grounded != 0) {
        Some(Break::Ground)
    } else if span.iter().any(|p| p.boarding != 0) {
        Some(Break::Intervening)
    } else {
        None
    }
}
pub(super) fn audit(atlas: &Atlas, graph: &[Links], g: &Guide) -> Result<()> {
    let mut nodes = vec![];
    let (mut assigned, mut ambiguous, mut ticks, mut hits) = (0, 0, 0, 0);
    for (i, r) in g.rides.iter().enumerate() {
        let samples: Vec<_> = (r.board..r.off)
            .map(|k| atlas.identify(&g.frames[k], g.normals[k]))
            .collect();
        let identified = samples.iter().filter(|s| matches!(s, Id::Patch(_))).count();
        ticks += samples.len();
        hits += identified;
        let node = vote(&samples);
        assigned += usize::from(matches!(node, Id::Patch(_)));
        ambiguous += usize::from(node == Id::Tied);
        let entry = endpoint(&samples, true);
        let exit = endpoint(&samples, false);
        nodes.push((entry, exit));
        println!(
            "ride={} tick={} duration={} matched_ticks={identified} node={node:?} entry={entry:?} exit={exit:?}",
            i + 1,
            r.board - g.zero,
            samples.len()
        );
    }
    println!(
        "rides={} assigned={assigned} ambiguous={ambiguous} missing={} contact_ticks={ticks} identified_ticks={hits}",
        nodes.len(),
        nodes.len() - assigned - ambiguous
    );
    let mut unique = BTreeSet::new();
    let (
        mut tp,
        mut ground,
        mut interrupted,
        mut unknown,
        mut same,
        mut distinct,
        mut covered,
        mut trivial,
    ) = (0, 0, 0, 0, 0, 0, 0, 0);
    let mut counts = [[0usize; 3]; 4];
    let mut unique_counts = counts;
    for (i, pair) in g.rides.windows(2).enumerate() {
        if let Some(why) = transfer(&g.frames, &pair[0], &pair[1]) {
            match why {
                Break::Teleport => tp += 1,
                Break::Ground => ground += 1,
                Break::Intervening => interrupted += 1,
            }
            continue;
        }
        let (Id::Patch(a), Id::Patch(b)) = (nodes[i].1, nodes[i + 1].0) else {
            unknown += 1;
            continue;
        };
        if a == b {
            same += 1;
            continue;
        }
        distinct += 1;
        let first = unique.insert((a, b));
        let row = &graph[a];
        trivial += usize::from(row.count <= 8);
        covered += usize::from(atlas.in_range(a, b));
        let flight = atlas.flight(a, &g.frames[pair[0].off]);
        for (j, links) in [&row.random, &row.near, &row.surface, &flight]
            .into_iter()
            .enumerate()
        {
            for (col, k) in [1, 4, 8].into_iter().enumerate() {
                if links.iter().take(k).any(|&v| v == b) {
                    counts[j][col] += 1;
                    unique_counts[j][col] += usize::from(first);
                }
            }
        }
        println!("observed={a}->{b} pool={} first={first}", row.count);
    }
    let all = nodes.len().saturating_sub(1);
    let eligible = unknown + same + distinct;
    if eligible + tp + ground + interrupted != all {
        return Err("transition accounting error".into());
    }
    println!(
        "opportunities={all} teleport={tp} ground={ground} intervening={interrupted} eligible={eligible} unknown={unknown} same={same} distinct={distinct} unique={} covered={covered} trivial={trivial}",
        unique.len()
    );
    for (i, name) in ["Shuffle", "Proximity", "Surface", "Ballistic"]
        .iter()
        .enumerate()
    {
        let [k1, k4, k8] = counts[i];
        let [u1, u4, u8] = unique_counts[i];
        println!("{name} k1={k1} k4={k4} k8={k8} unique1={u1} unique4={u4} unique8={u8}");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_endpoints_dont_relabel_a_curve_as_a_single_patch() {
        use Id::*;
        let s = [Patch(1), Patch(1), Patch(2), Patch(2), Patch(3), Patch(3)];
        assert_eq!(vote(&s), Tied);
        assert_eq!(endpoint(&s, true), Patch(1));
        assert_eq!(endpoint(&s, false), Patch(3));
        assert_eq!(
            endpoint(&[Patch(1), Missing, Patch(1), Missing], true),
            Missing
        );
    }
    #[test]
    fn no_transfer_through_ground_short_contact_or_teleport() {
        let mut frames = vec![Player::default(); 50];
        for i in (4..12).chain(32..40) {
            frames[i].boarding = 1;
        }
        let rides = crate::adviser::rides(&frames, 0, 800.);
        assert_eq!(rides.len(), 2);
        let check = |f: &[Player]| transfer(f, &rides[0], &rides[1]);
        assert_eq!(check(&frames), None);
        frames[22].boarding = 1;
        assert_eq!(check(&frames), Some(Break::Intervening));
        frames[20].grounded = 1;
        assert_eq!(check(&frames), Some(Break::Ground));
        frames[32].teleports = 1;
        assert_eq!(check(&frames), Some(Break::Teleport));
    }
    #[test]
    fn vote_requires_actual_majority() {
        use Id::*;
        assert_eq!(
            vote(&[Patch(1), Patch(1), Patch(1), Patch(2), Missing]),
            Patch(1)
        );
        assert_eq!(
            vote(&[Patch(1), Patch(1), Patch(1), Patch(2), Patch(2), Patch(2)]),
            Tied
        );
        assert_eq!(
            vote(&[Patch(1), Patch(1), Patch(1), Missing, Missing, Missing]),
            Missing
        );
        assert_eq!(vote(&[]), Missing);
    }
}
