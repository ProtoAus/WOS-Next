// SPDX-License-Identifier: GPL-2.0-or-later
//! A full main advances in place. A bonus is a local guide, never a Tape.
use super::{
    Chart, Checker, Cmd, Course, Map, Node, Path, Player, Route, Search, Stats, Target, TrialWorld,
    feed,
};
use std::{
    ffi::{CString, c_char},
    num::NonZeroUsize,
};
use wosnext::{Result, check, course::Kind};

unsafe extern "C" {
    fn motion_restart(player: *mut Player);
    fn motion_destination(name: *const c_char, pos: *mut f32, angles: *mut f32) -> i32;
}

pub(super) fn restart_bonus(world: &mut TrialWorld<'_>, track: NonZeroUsize) -> Result<Player> {
    let course = &mut world.course;
    let track = track.get();
    course.reset();
    check(course.arm(track, 1), "this map has no such bonus")?;
    let name = CString::new(course.current_target())?;
    let mut pos = [0.; 3];
    let mut angles = [0.; 2];
    // TrialWorld holds the Checker guard for this pinned BSP. As in Checker,
    // only the course can name the destination; placement follows a native reset.
    let found = unsafe { motion_destination(name.as_ptr(), pos.as_mut_ptr(), angles.as_mut_ptr()) };
    check(found == 1, "missing or ambiguous bonus start")?;
    let mut p = Player::default();
    unsafe { motion_restart(&mut p) };
    p.at_destination(pos, super::angle(angles[0]), angles[1]);
    course.restart();
    check(
        course.waiting() && course.attempt().leg() == (track, 1),
        "invalid bonus departure",
    )?;
    Ok(p)
}

impl<'a> Search<'a> {
    pub(super) fn open(
        chart: &'a Chart,
        maps: &Path,
        map: &'static Map,
        route: Route,
        draw: bool,
        bonus: Option<NonZeroUsize>,
    ) -> Result<(Self, Player)> {
        let mut world = TrialWorld {
            checker: Checker::open(maps, map)?,
            course: Course::load(maps, map.name)?,
            route,
            map,
            chart,
        };
        let start = if let Some(track) = bonus {
            restart_bonus(&mut world, track)?
        } else {
            world.checker.start_pose(route)?
        };
        let track = bonus.map_or(0, NonZeroUsize::get);
        let target = Target::from_map(chart, &world.course, (track, route.start()), 0, start)?;
        let mut cmd = Cmd::native_defaults();
        cmd.maxvelocity = world.course.max_velocity();
        let search = Search {
            world,
            bonus,
            target,
            cmd,
            stats: Stats::default(),
            feed: feed::Feed::new(draw),
            frontier: None,
        };
        Ok((search, start))
    }

    pub(super) fn finished(&self, was_running: bool) -> Result<bool> {
        let course = &self.world.course;
        let Some(track) = self.bonus else {
            return self.world.route.finished(was_running, course);
        };
        let now = course.attempt();
        check(
            now.leg() == (track.get(), 1)
                && now.kinds() == [Kind::Clean; 2]
                && !now.single()
                && !now.handed_over(),
            "left selected bonus",
        )?;
        check(
            now.running() || (was_running && now.over()) || (!was_running && course.waiting()),
            "invalid bonus boundary",
        )?;
        Ok(now.over())
    }

    // The beam shares an aim point. Only change it once a real timer split
    // was reached, retaining the exact prefixes that made that crossing.
    pub(super) fn advance(&mut self, beam: &[Node], next: &mut Vec<Node>) -> Result<bool> {
        let progress = |n: &Node| (n.state.attempt.leg(), n.state.attempt.checkpoints());
        if let Some(n) = next.iter().max_by_key(|n| progress(n))
            && progress(n) != progress(&beam[0])
        {
            let (leg, gates) = progress(n);
            self.target =
                Target::from_map(self.world.chart, &self.world.course, leg, gates, n.state.p)?;
            next.retain(|n| progress(n) == (leg, gates));
            return Ok(true);
        }
        Ok(false)
    }

    // No restore, retries or trailing commands. Departure is tick zero;
    // the finish itself contributes one full native step to the clock.
    pub(super) fn replay_local(
        &mut self,
        node: &Node,
        zero: usize,
        done: bool,
        mut observe: impl FnMut(Player) -> Result<()>,
    ) -> Result<()> {
        self.replay_commands(&node.path, zero, done, |_, _, _, p| observe(p))?;
        Ok(())
    }

    pub(super) fn replay_commands(
        &mut self,
        inputs: &[super::Input],
        zero: usize,
        done: bool,
        mut observe: impl FnMut(&Self, usize, Player, Player) -> Result<()>,
    ) -> Result<Player> {
        check(
            zero < super::LAUNCH && zero < inputs.len() && inputs.len() <= super::LAST,
            "invalid timed line length",
        )?;
        let mut p = self.reset()?;
        for (i, &input) in inputs.iter().enumerate() {
            check(!input.restarts(), "unexpected restart")?;
            let was = self.world.course.attempt();
            let before = p;
            self.tick(&mut p, input)?;
            let finished = self.finished(was.running())?;
            check(
                finished == (done && i + 1 == inputs.len()),
                "unexpected finish boundary",
            )?;
            let now = self.world.course.attempt();
            check(
                p.teleports == before.teleports
                    || finished
                    || (was.running() && now.leg() != was.leg()),
                "unexpected replay warp",
            )?;
            super::memory::check_clock(now, i, zero, self.cmd.dt)?;
            observe(self, i, before, p)?;
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires SURFLAB_GARDEN_MAPS with pinned Garden BSP and zones"]
    fn garden_main_continues_and_bonuses_replay_only_their_own_track() -> Result<()> {
        let maps = std::env::var_os("SURFLAB_GARDEN_MAPS").unwrap();
        let maps = Path::new(&maps);
        let map = Map::named("surf_garden").unwrap();
        let chart = Chart::prepare(maps, map, false)?;
        let open = |track| {
            Search::open(
                &chart,
                maps,
                map,
                Route::MAIN,
                false,
                NonZeroUsize::new(track),
            )
        };
        assert!(open(4).is_err());
        let mut goals = Vec::new();
        for track in 0..=3 {
            let (mut search, start) = open(track)?;
            let first_goal = search.target.point;
            assert!(!goals.contains(&first_goal));
            goals.push(first_goal);
            let width = if track == 0 { 24 } else { 1 };
            let node = search.run(start, width)?.expect("timed path");
            let (actual, stage) = node.state.attempt.leg();
            assert_eq!(actual, track);
            if track == 0 {
                assert!(stage > 1 && node.state.p.teleports > 0);
                assert_ne!(search.target.point, first_goal);
            } else {
                assert_eq!(stage, 1);
            }
            assert!(node.path.len() <= wosnext::labfeed::LAST);
            let zero = node.path.len() - 1 - node.elapsed as usize;
            let done = node.state.attempt.over();
            let mut last = None;
            search.replay_local(&node, zero, done, |p| {
                last = Some(p);
                Ok(())
            })?;
            assert_eq!(last, Some(node.state.p));
            assert!(
                search
                    .replay_local(&node, zero + 1, done, |_| Ok(()))
                    .is_err()
            );
            assert!(search.replay_local(&node, zero, !done, |_| Ok(())).is_err());
            if track != 0 {
                search.bonus = NonZeroUsize::new(track % 3 + 1);
                assert!(search.finished(true).is_err());
            }
        }
        Ok(())
    }
}
