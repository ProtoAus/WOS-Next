// SPDX-License-Identifier: GPL-2.0-or-later
//! Prefer an authored start with a reachable floor. Some hubs place players
//! over a drop normally routed by map logic; an empty box need not be safe.
use super::*;

const STARTS: [&str; 7] = [
    "info_player_start",
    "info_player_terrorist",
    "info_player_counterterrorist",
    "info_player_deathmatch",
    "info_player_teamspawn",
    "info_player_combine",
    "info_player_rebel",
];

/// Where the map itself puts a player, whatever there is to stand on.
pub(super) fn first(ents: &[Entity]) -> Option<Player> {
    STARTS.into_iter().find_map(|class| {
        ents.iter()
            .filter(|e| field(e, "classname") == class)
            .find_map(pose)
    })
}

pub(super) fn needs_platforms(hulls: &Hulls, ents: &[Entity], events: &[Trigger]) -> bool {
    let unsupported = |pos| {
        let hit = hulls.trace(pos, add(pos, [0., 0., -192.]), STAND);
        (!hit.stuck && hit.normal[2] < 0.7, hit.time)
    };
    let Some(p) = first(ents) else {
        return false;
    };
    let (missing, time) = unsupported(p.pos);
    if missing {
        return true;
    }
    // In a staging room the brush beneath the team spawn isn't the
    // playable floor. Also check where its entry teleporter sends us.
    let mut touched = vec![];
    hulls.events(add(p.pos, [0., 0., -192. * time]), STAND, &mut touched);
    touched.iter().any(|&i| {
        matches!(&events[i].event,
        Event::Teleport { dest, landmark: None, .. } if events[i].open() && unsupported(dest.pos).0)
    })
}

pub(super) fn choose(
    hulls: &Hulls,
    ents: &[Entity],
    events: &[Trigger],
    legacy: bool,
) -> Result<Player> {
    let mut first_clear = None;
    let mut first_stage = None;
    let mut touched = Vec::new();
    let mut floor = |pos: V, depth: f32| -> Option<V> {
        let down = hulls.trace(pos, add(pos, [0., 0., -depth]), STAND);
        if down.stuck || down.normal[2] < 0.7 {
            return None;
        }
        let feet = add(pos, [0., 0., -down.time * depth]);
        hulls.events(feet, STAND, &mut touched);
        if touched
            .iter()
            .any(|&i| events[i].open() && matches!(events[i].event, Event::Teleport { .. }))
        {
            return None;
        }
        let up = hulls.trace(feet, add(feet, [0., 0., 8.]), STAND);
        (!up.stuck && up.time >= 0.5).then_some(feet)
    };
    // A scripted respawn chamber can have a perfectly good floor but no
    // exit without map I/O. Prefer its paired main entry, not a bonus or
    // timer room. Don't run scripts or bypass the usual landing checks.
    if !legacy
        && ents.iter().any(|e| {
            field(e, "classname") == "info_player_start"
                && field(e, "targetname").eq_ignore_ascii_case("dest_respawn_main")
        })
        && let Some(entry) = ents.iter().find(|e| {
            field(e, "classname") == "info_teleport_destination"
                && field(e, "targetname").eq_ignore_ascii_case("dest_start_main")
        })
        && let Some(p) = pose(entry)
        && floor(p.pos, 192.).is_some()
    {
        return Ok(p);
    }
    for class in STARTS.into_iter().chain(["info_teleport_destination"]) {
        for e in ents
            .iter()
            .filter(|e| field(e, "classname") == class)
            .take(128)
        {
            let Some(mut p) = pose(e) else {
                continue;
            };
            let z = p.pos[2] - if legacy { 36. } else { 0. };
            for lift in [0., 1., 4., 18., 36., 64.] {
                p.pos[2] = z + lift;
                if hulls.trace(p.pos, p.pos, STAND).stuck {
                    continue;
                }
                first_clear.get_or_insert(p);
                if field(e, "targetname").eq_ignore_ascii_case("s1_start_dest") {
                    first_stage = Some(p);
                }
                if floor(p.pos, 192.).is_some() {
                    return Ok(p);
                }
                break;
            }
        }
    }
    // Keep intentional air starts when no nearby standing surface exists.
    // For deep spawn shafts probe a bounded set of ledges around the entry.
    for mut p in [first_clear, first_stage].into_iter().flatten() {
        for radius in [0., 64., 128., 256., 384., 512., 768., 1024., 1536., 2048.] {
            let directions = [
                [0., -1.],
                [0., 1.],
                [1., 0.],
                [-1., 0.],
                [1., 1.],
                [-1., 1.],
                [1., -1.],
                [-1., -1.],
            ];
            let count = if radius == 0. { 1 } else { directions.len() };
            for [x, y] in directions.into_iter().take(count) {
                let candidate = add(p.pos, [radius * x, radius * y, 16.]);
                let Some(feet) = floor(candidate, 4096.) else {
                    continue;
                };
                if hulls.trace(p.pos, candidate, STAND).time < 1. {
                    continue;
                }
                let free = [[64., 0., 0.], [-64., 0., 0.], [0., 64., 0.], [0., -64., 0.]]
                    .into_iter()
                    .any(|step| {
                        let end = add(feet, step);
                        hulls.trace(feet, end, STAND).time >= 1. && floor(end, 20.).is_some()
                    });
                if free {
                    p.pos = feet;
                    return Ok(p);
                }
            }
        }
    }
    first_clear.ok_or_else(|| "no clear local player spawn; use --preview".into())
}
