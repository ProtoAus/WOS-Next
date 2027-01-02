// SPDX-License-Identifier: GPL-2.0-or-later
//! Local SurfLab runs inside a disposable desktop process. The preview stream
//! contains only drawing samples; timed commands stay separate from run recordings.
mod search;
pub(super) mod study;
#[cfg(test)]
mod tests;
use super::{Game, Target};
use crate::{
    maps, paths,
    play::{
        Spawn,
        surf::{Chart, Surf},
    },
};
use std::sync::Arc;
use wosnext::{Result, check, course::Course, digest_hex, labfeed::Batch, labmemory::Session};

#[derive(Clone, Copy)]
pub(crate) struct LocalFiles {
    bsp: [u8; 32],
    zone: Option<[u8; 32]>,
}
impl LocalFiles {
    pub(super) fn new(bsp: [u8; 32], zone: Option<[u8; 32]>) -> Self {
        Self { bsp, zone }
    }
    pub(super) fn token(self) -> String {
        let mut key = digest_hex(self.bsp);
        if let Some(zone) = self.zone {
            key.push_str(&digest_hex(zone));
        }
        key
    }
}
impl Game {
    pub(crate) fn mount_guide(&mut self, bsp: [u8; 32], zone: Option<[u8; 32]>) {
        self.guide_files = self.surf.as_ref().map(|_| LocalFiles { bsp, zone });
    }
}

#[cfg(test)]
pub(in crate::play) fn test_line(game: &mut Game, target: Target) -> Result<Batch> {
    let mut line = None;
    search::solve(game, target, &mut Session::default(), None, |b| {
        b.validate()?;
        if b.final_line() {
            line = Some(b);
        }
        Ok(())
    })?;
    line.ok_or_else(|| "no final line".into())
}

fn open(name: &str) -> Result<Game> {
    let (id, _) = maps::find(name)?;
    check(!native(&id.to_ascii_lowercase()), "use the native worker")?;
    mount(name)
}
fn native(key: &str) -> bool {
    maps::compat::course(key) && !maps::compat::local_revision(&paths::course_maps(key), key)
}

/// Any map under the local mover, also one that has a native worker. What is
/// found here on such a map is a path to try, never a result.
fn mount(name: &str) -> Result<Game> {
    let (id, file) = maps::find(name)?;
    let key = id.to_ascii_lowercase();
    let root = paths::course_maps(&key);
    let mut bsp = [0; 32];
    let (files, _) = maps::read_bsp(&id, &file, false, true, Some(&mut bsp))?;
    let world = if native(&key) {
        Surf::read_slabs(&files)?
    } else {
        Surf::read(&files)?
    };
    let mut game = Game::spawn(Spawn::local(world.spawn));
    game.points = maps::viewpoints(&files)?;
    game.begin_surf(Box::new(world));
    let mut zone = None;
    if let Ok((course, digest)) = Course::local_identified(&root, &key) {
        game.cmd.maxvelocity = course.max_velocity();
        game.course = Some(course);
        zone = Some(digest);
    }
    game.mount_guide(bsp, zone);
    Ok(game)
}

/// What a planned search needs besides the map in play: the chart to plan on
/// and a way to open more copies for its threads.
fn deep_map(name: &str, game: &Game) -> Result<(Chart, Arc<search::Open>)> {
    let chart = chart(name, game)?;
    let key = game.guide_files.ok_or("missing local map")?.token();
    let name = name.to_owned();
    let copy = Arc::new(move || {
        let game = mount(&name)?;
        check(
            game.guide_files.is_some_and(|f| f.token() == key),
            "map or timer changed while searching",
        )?;
        Ok(game)
    });
    Ok((chart, copy))
}

/// A second, independent reading of the mounted map, for the route planner.
/// Only trusted to order a search, yet it must be the same file.
fn chart(name: &str, game: &Game) -> Result<Chart> {
    let (id, file) = maps::find(name)?;
    let mut bsp = [0; 32];
    let (files, _) = maps::read_bsp(&id, &file, false, true, Some(&mut bsp))?;
    check(
        game.guide_files.is_some_and(|f| f.bsp == bsp),
        "map changed while planning",
    )?;
    Chart::read(&files, native(&id.to_ascii_lowercase()))
}

fn select(game: &Game, token: &str) -> Result<Target> {
    let target = Target::parse(
        token,
        game.course.as_ref().is_some_and(Course::staged),
        (0, 1),
    )?;
    check(
        target.token() == token
            && game
                .course
                .as_ref()
                .map_or(target == Target::Main, |course| {
                    course.legs().contains(&target.leg())
                }),
        "invalid local guide route",
    )?;
    Ok(target)
}

pub(crate) fn local_worker(args: &[String], memory: &mut Session) -> Result<()> {
    let [_, name, route, key] = args else {
        return Err("invalid local guide request".into());
    };
    let mut game = if std::env::var(super::job::SCOUT).as_deref() == Ok("1") {
        mount(name)?
    } else {
        open(name)?
    };
    check(
        game.guide_files.unwrap().token() == *key,
        "map or timer changed; reload before searching",
    )?;
    let target = select(&game, route)?;
    let mut out = std::io::stdout().lock();
    // Only Deep plans a route. Without a chart it still has its older passes.
    let plan = if search::deep_requested(memory) {
        deep_map(name, &game).ok()
    } else {
        None
    };
    search::solve(&mut game, target, memory, plan, |batch: Batch| {
        batch.write_to(&mut out)
    })
}
