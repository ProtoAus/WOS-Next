// SPDX-License-Identifier: GPL-2.0-or-later
//! Local SurfLab runs inside a disposable desktop process. Only bounded preview
//! points leave this process. No native BSP loader, saves, scores or uploader.
mod search;
#[cfg(test)]
mod tests;
use super::{Game, Target};
use crate::{
    maps, paths,
    play::{Spawn, surf::Surf},
};
use wosnext::{Result, check, course::Course, digest_hex, labfeed::Batch};

#[derive(Clone, Copy)]
pub(crate) struct LocalFiles {
    bsp: [u8; 32],
    zone: Option<[u8; 32]>,
}
impl LocalFiles {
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
    search::solve(game, target, |b| {
        b.validate()?;
        if b.final_line() {
            line = Some(b);
        }
        Ok(())
    })?;
    line.ok_or_else(|| "no final line".into())
}

fn open(name: &str) -> Result<Game> {
    let (id, file) = maps::find(name)?;
    let key = id.to_ascii_lowercase();
    let root = paths::course_maps(&key);
    check(
        !maps::compat::course(&key) || maps::compat::local_revision(&root, &key),
        "use the native worker",
    )?;
    let mut bsp = [0; 32];
    let (files, _) = maps::read_bsp(&id, &file, false, true, Some(&mut bsp))?;
    let world = Surf::read(&files)?;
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

pub(crate) fn local_worker(args: &[String]) -> Result<()> {
    let [_, name, route, key] = args else {
        return Err("invalid local guide request".into());
    };
    let mut game = open(name)?;
    check(
        game.guide_files.unwrap().token() == *key,
        "map or timer changed; reload before searching",
    )?;
    let target = select(&game, route)?;
    let mut out = std::io::stdout().lock();
    search::solve(&mut game, target, |batch: Batch| batch.write_to(&mut out))
}
