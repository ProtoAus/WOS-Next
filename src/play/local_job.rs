// SPDX-License-Identifier: GPL-2.0-or-later
//! Headless replay for the Next local BSP mover. The inbox, not this process,
//! supplies the allowlist, checker hash and immutable map files. No .run, device
//! events, client state, time stamps, save coordinates or map downloads here.
use super::{
    Game, Spawn,
    local_tape::{self, Build, Tape},
    surf::Surf,
};
use crate::{
    course::Course,
    maps,
    pack::{Files, Result, bounded, check},
};
use std::path::Path;
use wosnext::commands::{LONGEST_TICKS, Route};

#[cfg(any(local_replay_only, test))]
#[allow(dead_code)]
pub(crate) mod cup;
#[cfg(any(local_replay_only, test))]
#[allow(dead_code)]
mod official;
#[cfg(test)]
mod tests;

impl Game {
    pub(crate) fn enable_submissions(&mut self, name: &str, bsp: [u8; 32], zone: Option<[u8; 32]>) {
        if let Some(zone) = zone
            && let Some(surf) = &self.surf
            && self.course.is_some()
        {
            self.record.enable_local(Build {
                map: name.to_ascii_lowercase(),
                bsp,
                zone,
                level: surf.rules(),
            });
        }
    }
}

type World = fn(&Files) -> Result<Surf>;

fn open(root: &Path, name: &str) -> Result<(Build, Game)> {
    open_file(root, name, &root.join(format!("{name}.bsp")), Surf::read)
}

/// The map as it was when this was recorded: terrain only held from above
/// until v0.1.0-alpha.7.
fn open_for(root: &Path, tape: &Build) -> Result<(Build, Game)> {
    let now = open(root, &tape.map)?;
    if now.0.token() == tape.token() {
        return Ok(now);
    }
    let file = root.join(format!("{}.bsp", tape.map));
    let then = open_file(root, &tape.map, &file, Surf::read_thin)?;
    check(then.0.token() == tape.token(), "wrong operator assets")?;
    Ok(then)
}

fn open_file(root: &Path, name: &str, file: &Path, world: World) -> Result<(Build, Game)> {
    check(
        (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b)),
        "invalid map",
    )?;
    check(
        !maps::compat::course(name) || maps::compat::local_revision(root, name),
        "native course needs native checker",
    )?;
    let (course, zone) = Course::local_identified(root, name)?;
    let mut bsp = [0; 32];
    let (files, _) = maps::read_bsp(name, file, false, true, Some(&mut bsp))?;
    let world = world(&files)?;
    let level = world.rules();
    let mut g = Game::spawn(Spawn::local(world.spawn));
    g.begin_surf(Box::new(world));
    g.points = maps::viewpoints(&files)?;
    g.cmd.maxvelocity = course.max_velocity();
    g.course = Some(course);
    g.place(0, 1, false)?;
    check(g.course.as_ref().unwrap().waiting(), "no main start")?;
    Ok((
        Build {
            map: name.into(),
            bsp,
            zone,
            level,
        },
        g,
    ))
}

pub(super) fn replay(game: &mut Game, tape: &Tape) -> Result<i32> {
    let (track, stage) = tape.origin;
    let (target, split) = tape.route;
    check(track == target && stage <= split, "wrong recording origin")?;
    check(
        game.course.as_ref().unwrap().legs().contains(&tape.route),
        "route unavailable",
    )?;
    game.place(track, stage.max(1), stage != 0 || track != 0)?;
    let start = game.course.as_ref().unwrap();
    check(
        start.waiting() && start.attempt().leg() == (track, stage.max(1)),
        "wrong start",
    )?;
    let mut cmd = game.cmd;
    for (index, input) in tape.inputs.iter().enumerate() {
        if input.restarts() {
            let c = game.course.as_ref().unwrap();
            check(
                c.attempt().running() && c.attempt().leg().0 == track,
                "invalid restart",
            )?;
            game.restart();
        }
        input.apply(&mut game.player, &mut cmd);
        let before = game.course.as_ref().unwrap().attempt();
        game.step(cmd);
        let c = game.course.as_ref().unwrap();
        let now = c.attempt();
        // A standalone attempt on another stage, or a fresh main following a
        // reset into another start, cannot stand in for the declared origin.
        check(
            now.leg().0 == track && (track != 0 || now.single() == (stage != 0)),
            "route changed",
        )?;
        let measured = match tape.route {
            (0, 0) => Route::MAIN.time(&before, c),
            (0, n) => Route::stage(n.try_into()?)?.time(&before, c),
            (_, 0) if before.running() && now.over() => now.clock(),
            _ => None,
        };
        if let Some(seconds) = measured {
            check(index + 1 == tape.inputs.len(), "input after finish")?;
            check(
                seconds == f64::from(tape.elapsed) * f64::from(cmd.dt),
                "wrong time",
            )?;
            return Ok(game.player.teleports);
        }
        check(!c.finished(), "wrong finish")?;
    }
    Err("unfinished route".into())
}

fn reject(reason: &str) -> ! {
    println!("WOS1 rejected {reason}");
    std::process::exit(2)
}

pub(crate) fn command(args: &[String]) -> Result<()> {
    const ID: &str = env!("COURSE_ID");
    crate::loading::configure(1, false)?;
    match args {
        #[cfg(local_replay_only)]
        [flag, maps, name, contract] if flag == "--cup" && contract == ID => {
            cup::serve(Path::new(maps), name)?
        }
        #[cfg(local_replay_only)]
        [flag, maps, name, files @ ..] if flag == "--official" => {
            official::compare(Path::new(maps), name, files)?
        }
        [flag] if flag == "--local-job-info" => println!("WOSLOC01 {ID}"),
        [flag, maps, name] if flag == "--local-job-build" => {
            let (build, _) = open(Path::new(maps), name)?;
            println!("WOSLOC01 {} {}", build.rules(), build.token());
        }
        [flag, maps, path, cap] if flag == "--local-job" => {
            let cap: usize = cap.parse()?;
            check((2..=LONGEST_TICKS).contains(&cap), "invalid cap")?;
            let bytes = bounded(path, 224 + 24 * cap)?;
            let tape = local_tape::decode(&bytes, cap).unwrap_or_else(|_| reject("format"));
            drop(bytes);
            let (build, mut game) = open_for(Path::new(maps), &tape.build)?;
            let teleports = replay(&mut game, &tape).unwrap_or_else(|_| reject("replay"));
            let route = match tape.route {
                (0, 0) => "local-main".into(),
                (0, n) => format!("local-stage_{n}"),
                (n, _) => format!("local-bonus_{n}"),
            };
            // Parts are a declaration in the sealed recording, not something
            // the movement simulation can infer. The worker compares them.
            debug_assert!(tape.parts > 0);
            println!(
                "WOS1 checked {} {} {route} {} {teleports}",
                build.rules(),
                build.map,
                tape.elapsed
            );
        }
        _ => return Err("invalid local checker arguments".into()),
    }
    Ok(())
}
