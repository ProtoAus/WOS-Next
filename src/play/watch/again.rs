// SPDX-License-Identifier: GPL-2.0-or-later
//! Back into a run: the player's own last tries to go back in, and playing on
//! from the moment on screen, in those or in any recording.
use super::{Console, Game, Replay, STEP, Show, Watch, axis};
use crate::{
    course::Kind,
    pack::*,
    play::{
        history::Local,
        record::{self, Own, Tape, snap::Snap},
        saves::{Found, file::Head},
    },
};
use std::time::{Duration, Instant};

/// Ticks a second while a key for back or forth is held: slow at first, then
/// quicker for this many seconds, and on from there in a long run.
const RATE: [f32; 2] = [30., 600.];
const QUICKER: f32 = 2.;
/// No slower than this in the end: seconds from one end of a run to the other.
const ACROSS: f32 = 10.;
/// Within this time the second press of the rewind key.
const SURE: Duration = Duration::from_secs(2);

fn confirm_rewind(running: bool, clean: bool, stage_clean: bool, confirmed: bool) -> bool {
    running && (clean || stage_clean) && !confirmed
}

fn rate(held: f32, span: f32) -> f32 {
    let more = (held - QUICKER).max(0.);
    let most = (span / ACROSS).max(RATE[1]);
    let quick = RATE[0] + (RATE[1] - RATE[0]) * (held / QUICKER).min(1.);
    (quick * more.exp2()).min(most)
}

impl Watch {
    /// The player's own try, to go back in.
    pub fn own(&self) -> bool {
        !self.tries.is_empty()
    }

    /// Back and forth with the strafe keys.
    pub(super) fn scrub(&mut self, c: &Console, seconds: f32) {
        let way = axis(c, "+moveright", "+moveleft");
        if way != 0. && self.camera.is_none() {
            self.playing = false;
            self.scrub += seconds;
            let rate = rate(self.scrub, (self.end - self.begin) as f32);
            self.seek(self.at + f64::from(way * rate * seconds));
        } else if std::mem::take(&mut self.scrub) > 0. {
            // Between two ticks nobody can go on.
            self.seek(self.at.round());
        }
    }

    /// The last tick before this one on which the stage was flown in one go.
    fn clean(&mut self, tick: u32) -> u32 {
        if self.run.clean <= tick {
            return self.run.clean;
        }
        let i = self.part(tick);
        for t in (self.parts[i].first..=tick).rev() {
            let a = self.parts[i].sample(t).and_then(|s| s.local.attempt);
            if a.is_some_and(|a| a.kinds()[1] == Kind::Clean) {
                return t;
            }
        }
        let ends = self.run.splits.iter().rev().map(|s| s.tick);
        let from = ends.into_iter().find(|&t| t <= tick).unwrap_or(0);
        let cuts = &mut self.run.cuts.iter().copied();
        cuts.find(|c| (from..tick).contains(c)).unwrap_or(from)
    }
}

impl Game {
    /// The rewind key. In a rewind it shows the other try, or ends it. Returns
    /// what there is to say.
    pub(in crate::play) fn rewind_key(&mut self, c: &Console) -> Result<Option<String>> {
        if let Some(w) = self.watch.as_ref().filter(|w| w.own()) {
            if let [now, other] = &w.tries[..] {
                let tries = vec![other.clone(), now.clone()];
                return self.go_back_in(tries).map(|()| None);
            }
            self.close_watch();
            return Ok(None);
        }
        self.close_watch();
        let course = self
            .course
            .as_ref()
            .filter(|_| self.surf.is_none() && self.camera.is_none())
            .ok_or("rewind needs a map with a timer")?;
        let own = |other| self.record.own(&self.player, other);
        let tries = [own(false), own(true)];
        let tries = tries.into_iter().flatten().collect::<Vec<_>>();
        let why = if c.on("run_record") {
            "nothing to rewind yet"
        } else {
            "rewind needs the recording: run_record 1"
        };
        check(!tries.is_empty(), why)?;
        // Even when the previous try is shown first, closing the viewer
        // will segment the *live* run. Warn before opening either one.
        let a = course.attempt();
        let [clean, stage_clean] = a.kinds().map(|k| k == Kind::Clean);
        let sure = self.asked.take().is_some_and(|at| at.elapsed() < SURE);
        if confirm_rewind(a.running(), clean, stage_clean, sure) {
            self.asked = Some(Instant::now());
            let what = if clean { "run" } else { "stage" };
            return Ok(Some(format!(
                "Rewind makes this {what} a segmented one. Press again to rewind"
            )));
        }
        self.go_back_in(tries).map(|()| None)
    }

    fn go_back_in(&mut self, tries: Vec<Own>) -> Result<()> {
        let t = &tries[0];
        self.show(Show {
            run: t.run.clone(),
            time: t.time,
            from: t.from,
            begin: t.from.saturating_sub(super::LEAD),
            last: t.run.ticks,
            tries,
        })
    }

    /// Have a save of the moment on screen, and stay.
    pub(in crate::play) fn save_here(&mut self) -> Result<String> {
        let (mut found, why) = self.moment()?;
        Ok(self.save_found(&mut found)? + why)
    }

    /// Play on from the moment on screen at once. It becomes a save as well.
    pub(in crate::play) fn play_from_here(&mut self) -> Result<String> {
        let (found, why) = self.moment()?;
        let w = self.watch.take().ok_or("nothing is shown")?;
        self.go_on_from(found)
            .map(|said| said + why)
            .inspect_err(|_| {
                self.back(w.live);
            })
    }

    /// The moment on screen, as a save has it, and what it is worth.
    fn moment(&mut self) -> Result<(Found, &'static str)> {
        let shown = |w: &mut Box<Watch>| w.posed.is_some();
        let mut w = self.watch.take_if(shown).ok_or("not ready yet")?;
        // As while preparing: teleports of the flying are not of the picture.
        let epoch = self.strafe_epoch;
        let found = self.moment_of(&mut w);
        self.strafe_epoch = epoch;
        w.flown = true;
        self.watch = Some(w);
        found
    }

    fn moment_of(&mut self, w: &mut Watch) -> Result<(Found, &'static str)> {
        let at = w.posed.ok_or("not ready yet")?;
        let tick = (at.ceil() as u32).saturating_sub(1).min(w.last);
        // In the mover itself. Only the picture has it so far.
        let flown = self.fly_to(w, at, tick);
        let mut why = "";
        if let Err(e) = &flown {
            check(w.drawn, &e.to_string())?;
            let i = w.part(tick);
            let s = w.parts[i].sample(tick).ok_or("not ready yet")?;
            s.local.apply(self);
            self.player = s.player;
            let i = w.part(tick + 1);
            [self.player.pitch, self.player.yaw] = w.parts[i].looks.at(at);
            why = "   (practice: the movement has changed since)";
        } else if !w.own() && ![self.record.player(), "Player"].contains(&&*w.run.player) {
            why = "   (practice: someone else's run)";
        }
        let course = self.course.as_mut().ok_or("no course on this map")?;
        if !why.is_empty() || w.time.kind == Kind::Practice {
            course.at_best(Kind::Practice);
        }
        let a = course.attempt();
        let clean = match a.kinds()[1] {
            Kind::Clean => tick,
            _ => w.clean(tick),
        };
        let tape = flown.as_ref().ok();
        let tape = tape.and_then(|r| Tape::until(r, self, clean));
        let local = Local::from_game(self);
        let exact = flown.is_ok().then(|| self.capture(local).ok()).flatten();
        let ticks = a
            .clock()
            .map_or(tick, |s| (s / STEP.as_secs_f64()).round() as u32);
        let mut line = w.run.line(tick, ticks)?;
        line.reach(self.player.pos);
        let head = Head {
            created: record::now(),
            map_bytes: self.saves.map_bytes,
            player: self.player,
            attempt: Some(a),
            ticks: line.ticks,
            carried: flown.is_ok().then(|| record::carried().0),
            tape: tape.as_ref().map(|t| (t.run.data.len(), t.run.ticks)),
            ..Default::default()
        };
        let found = Found {
            head,
            exact: exact.map(|state| (state, local)),
            tape,
            line,
        };
        Ok((found, why))
    }

    /// Fly to this moment once more, from the last snapshot before it.
    fn fly_to(&mut self, w: &mut Watch, at: f64, tick: u32) -> Result<Replay> {
        let snaps = w.run.snaps.iter().rev().filter(|_| w.snaps);
        let near = snaps.into_iter().find(|s| s.ticks <= tick).cloned();
        let mut fly = |from: Option<&Snap>| -> Result<Replay> {
            self.ticks = 0;
            self.warped = false;
            let mut r = Replay::begin(w.run.clone(), from, self)?;
            r.reach(at, self)?;
            Ok(r)
        };
        let r = match fly(near.as_deref()) {
            Err(_) if near.is_some() => fly(None),
            done => done,
        }?;
        let i = w.part(tick);
        let same = w.parts[i].sample(tick).is_none_or(|s| {
            let bits = |p: &super::Player| [p.pos, p.vel].map(|v| v.map(f32::to_bits));
            bits(&s.player) == bits(&self.player)
        });
        check(same, "this moment could not be flown to again")?;
        Ok(r)
    }
}

#[cfg(test)]
mod tests;
