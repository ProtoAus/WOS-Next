// SPDX-License-Identifier: GPL-2.0-or-later
//! Local launch regression, not a timer or rendering test. Use an empty
//! WOS_MAP_PREFIX for the whole installation; the default is one small prefix.
//! WOS_MAP_PREFIX='' WOS_MAP_SLICE=0/10 selects catalog indices 0, 10, 20, ...
use super::{Console, Game, Mode, Start, maps};
use crate::{
    pack::{Result, check},
    play::MOVER,
    video::Event,
};

fn playable(g: &Game) -> Result<()> {
    check(
        g.camera.is_none() && !g.noclip && g.cmd.noclip == 0,
        "viewer or noclip",
    )?;
    let p = g.player;
    check(
        p.pos
            .into_iter()
            .chain(p.vel)
            .chain([p.yaw, p.pitch])
            .all(f32::is_finite),
        "nonfinite pose",
    )
}

fn settle(g: &mut Game, c: &mut Console) -> Result<()> {
    // Starts above the floor are intentional. Let actual idle ticks find it.
    for _ in 0..600 {
        g.tick(c);
        playable(g)?;
        if g.player.grounded != 0 {
            return Ok(());
        }
    }
    Err("did not land".into())
}

fn restart(g: &mut Game, c: &mut Console) -> Result<()> {
    c.run("restart");
    g.actions(c);
    playable(g)?;
    check(g.player.vel == [0.; 3], "restart retained velocity")?;
    if let Some(world) = &g.surf
        && g.course.is_none()
    {
        check(
            g.player.pos == world.spawn.pos,
            "free play did not reset to spawn",
        )?;
    }
    // Native course restarts may use a stage target instead of the initial spawn.
    settle(g, c)
}

fn exercise(id: &str) -> Result<()> {
    let level = maps::name(id)?;
    let mode = Mode::select(&level, false, false)?.for_play(&level);
    let (files, bsp) = maps::load_level(&level, mode.native(), mode == Mode::Surf)?;
    let setup = Start::read(&files, &level, mode, mode == Mode::Hallway)?;
    let spawn = setup.stage(bsp)?;
    let mut c = Console::new(&level, setup.practice);
    let mut g = setup.spawn(spawn, &mut c);
    check(g.surf.is_some() == (mode == Mode::Surf), "wrong mover")?;
    playable(&g)?;
    settle(&mut g, &mut c)?;

    // A start may face a wall. Try separate short presses from rest, and
    // require commanded, grounded progress rather than a teleport or fall.
    let mut walked = false;
    for key in ["W", "S", "A", "D"] {
        let start = g.player;
        c.event(&Event::sample(0, 2, key));
        for _ in 0..8 {
            g.tick(&mut c);
            playable(&g)?;
            let p = g.player;
            if p.teleports != start.teleports || p.grounded == 0 {
                break;
            }
            let (s, cos) = start.yaw.to_radians().sin_cos();
            let (x, y) = (p.pos[0] - start.pos[0], p.pos[1] - start.pos[1]);
            let forward = g.cmd.forward.signum() * (x * cos + y * s);
            let side = g.cmd.side.signum() * (x * s - y * cos);
            if (g.cmd.forward != 0. && forward > 1. || g.cmd.side != 0. && side > 1.)
                && p.speed() > 1.
            {
                walked = true;
                break;
            }
        }
        c.event(&Event::sample(0, 3, key));
        restart(&mut g, &mut c)?;
        if walked {
            break;
        }
    }
    check(walked, "no grounded movement from spawn")?;
    let floor = g.player;
    c.event(&Event::sample(0, 2, "Space"));
    g.tick(&mut c);
    c.event(&Event::sample(0, 3, "Space"));
    playable(&g)?;
    let p = g.player;
    check(
        g.cmd.jump != 0
            && p.teleports == floor.teleports
            && p.grounded == 0
            && p.vel[2] > 0.
            && p.pos[2] > floor.pos[2],
        "no jump from rest",
    )?;
    restart(&mut g, &mut c)
}

#[test]
#[ignore = "requires installed maps; run serially under the game lock"]
fn launch_walk_jump_restart() -> Result<()> {
    let _guard = MOVER.lock().unwrap();
    let prefix = std::env::var("WOS_MAP_PREFIX")
        .unwrap_or_else(|_| "surf_kitsune".into())
        .to_ascii_lowercase();
    let slice = std::env::var("WOS_MAP_SLICE").unwrap_or_else(|_| "0/1".into());
    let (part, total) = slice.split_once('/').ok_or("expected WOS_MAP_SLICE=i/n")?;
    let (part, total) = (part.parse::<usize>()?, total.parse::<usize>()?);
    check(part < total, "expected 0 <= i < n for WOS_MAP_SLICE")?;
    let mut count = 0;
    let mut failed = Vec::new();
    for (index, (id, _)) in maps::catalog()?.into_iter().enumerate() {
        if index % total != part || !id.to_ascii_lowercase().starts_with(&prefix) {
            continue;
        }
        count += 1;
        if let Err(e) = exercise(&id) {
            failed.push(format!("{id}: {e}"));
        }
    }
    check(
        count > 0,
        "no maps matched WOS_MAP_PREFIX and WOS_MAP_SLICE",
    )?;
    eprintln!(
        "launch checks {slice}: {}/{count} passed",
        count - failed.len()
    );
    check(failed.is_empty(), &failed.join("\n"))
}
