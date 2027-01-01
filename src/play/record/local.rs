// SPDX-License-Identifier: GPL-2.0-or-later
//! Local timer evidence. Only resolved movement commands since a successful
//! Surf restart, never device events, poses, native state or disk saves.
use super::{Cmd, Console, Game, Job, Kind, Player, Recorder, Time, file, writer};
use crate::{
    course::Course,
    pack::{Result, bounded, hash},
    play::local_tape::{self, Build},
};
use std::{fs, path::PathBuf, sync::Arc};
use wosnext::commands::{Input, LONGEST_TICKS};

#[cfg(test)]
mod tests;

type Route = (usize, usize);
const PAGE: usize = 1024;
// Count unique pages across the live run, save branches and pending writes.
const PAGES: usize = 3 * LONGEST_TICKS.div_ceil(PAGE);

#[derive(Clone)]
struct Page {
    inputs: Vec<Input>,
    _budget: Arc<()>,
}

/// Saves share whole pages. The next tick copies at most one partial page.
#[derive(Clone)]
pub(in crate::play) struct Prefix {
    origin: Route,
    revision: u64,
    retry: bool,
    len: usize,
    pages: Vec<Arc<Page>>,
}

impl Prefix {
    fn new((revision, origin): (u64, Route)) -> Self {
        Self {
            origin,
            revision,
            retry: false,
            len: 0,
            pages: vec![],
        }
    }

    fn push(&mut self, input: Input, budget: &Arc<()>) {
        if self.len.is_multiple_of(PAGE) {
            self.pages.push(Arc::new(Page {
                inputs: Vec::with_capacity(PAGE),
                _budget: budget.clone(),
            }));
        }
        let page = Arc::make_mut(self.pages.last_mut().unwrap());
        page.inputs.push(if std::mem::take(&mut self.retry) {
            input.after_restart()
        } else {
            input
        });
        self.len += 1;
        self.revision = self.revision.wrapping_add(1);
    }
}

pub(super) struct Session {
    build: Build,
    dir: PathBuf,
    active: Option<Prefix>,
    enabled: bool,
    budget: Arc<()>,
}

impl Recorder {
    pub(crate) fn enable_local(&mut self, build: Build) {
        let Some(dir) = &self.dir else { return };
        if !self.local || !self.map.eq_ignore_ascii_case(&build.map) || build.token().is_empty() {
            return;
        }
        self.evidence = Some(Session {
            dir: dir.with_file_name(&build.map),
            build,
            active: self.local_start.take().map(Prefix::new),
            enabled: true,
            budget: Arc::new(()),
        });
    }

    pub(in crate::play) fn restart_local(&mut self, course: &Course, revision: u64) {
        let a = course.attempt();
        let start = course.waiting().then(|| (revision, file::leg(&a)));
        let Some(session) = &mut self.evidence else {
            self.local_start = start;
            return;
        };
        if !session.enabled {
            return;
        }
        // Retrying the current stage of a full run keeps the main clock and
        // the original prefix. The verifier repeats the restart before moving.
        if a.running()
            && let Some(p) = &mut session.active
            && p.revision.wrapping_add(1) == revision
            && p.len != 0
        {
            p.retry = true;
            p.revision = revision;
        } else {
            session.active = start.map(Prefix::new);
        }
    }

    pub(in crate::play) fn local_prefix(&self, revision: u64) -> Option<Prefix> {
        let p = self.evidence.as_ref()?.active.as_ref()?;
        (p.revision == revision).then(|| p.clone())
    }

    pub(in crate::play) fn resume_local(&mut self, prefix: Option<&Prefix>, revision: u64) {
        let Some(session) = &mut self.evidence else {
            return;
        };
        session.active = prefix.filter(|_| session.enabled).cloned().map(|mut p| {
            p.revision = revision;
            p
        });
    }
}

impl Game {
    /// Observe opt-out even when a held save consumes no simulation ticks.
    pub(in crate::play) fn local_consent(&mut self, c: &Console) {
        let Some(session) = &mut self.record.evidence else {
            return;
        };
        let enabled = c.on("run_record") && c.on("run_send");
        if !enabled && session.enabled {
            session.active = None;
            for save in &mut self.saves.list {
                save.prefix = None;
            }
        }
        session.enabled = enabled;
        // Long, divergent save branches can fill the shared page budget.
        // Retire only their evidence, not the exact practice saves themselves.
        if Arc::strong_count(&session.budget) > PAGES {
            for save in &mut self.saves.list {
                save.prefix = None;
                if Arc::strong_count(&session.budget) <= PAGES {
                    break;
                }
            }
        }
    }
}

impl Session {
    pub(super) fn tick(
        &mut self,
        revision: u64,
        course: &Course,
        player: &Player,
        cmd: &Cmd,
        c: &Console,
    ) {
        let Some(mut p) = self.active.take() else {
            return;
        };
        let attempt = course.attempt();
        if !self.enabled
            || p.revision != revision
            || p.len >= LONGEST_TICKS
            || Arc::strong_count(&self.budget) > PAGES
            || attempt.over()
            || attempt.kinds().contains(&Kind::Practice)
            || !c.standard("host_timescale")
            || !c.standard("sv_maxvelocity")
        {
            return;
        }
        let Ok(input) = Input::capture([player.pitch, player.yaw], cmd) else {
            return;
        };
        let rules = Cmd {
            maxvelocity: course.max_velocity(),
            ..Cmd::native_defaults()
        };
        if file::rules(cmd) != file::rules(&rules) || cmd.version != rules.version {
            return;
        }
        p.push(input, &self.budget);
        self.active = Some(p);
    }

    pub(super) fn submit(&self, time: Time, writer: &mut writer::Writer) {
        let Some(p) = &self.active else { return };
        // Course adds the exact f32 step as f64. No rounding of a negative,
        // fractional or otherwise unrepresentable clock into a plausible PB.
        let ticks = time.seconds / f64::from(Cmd::native_defaults().dt);
        if time.kind == Kind::Practice
            || !(1.0..p.len as f64).contains(&ticks)
            || ticks.fract() != 0.
            || (time.kind == Kind::Clean) != (time.segments == 1)
        {
            return;
        }
        writer.send(Job::Local(Box::new(Candidate {
            dir: self.dir.clone(),
            build: self.build.clone(),
            prefix: p.clone(),
            route: time.leg,
            elapsed: ticks as u32,
            parts: time.segments,
        })));
    }
}

pub struct Candidate {
    dir: PathBuf,
    build: Build,
    prefix: Prefix,
    route: Route,
    elapsed: u32,
    parts: u32,
}

fn group(build: &Build, (track, stage): Route, parts: u32) -> String {
    let key = format!("{}:{track}:{stage}:{}", build.token(), parts > 1);
    format!("1-{}-", hash(key.as_bytes()))
}

fn name(group: &str, ticks: u32, bytes: &[u8]) -> String {
    let sum = bytes[bytes.len() - 32..].try_into().unwrap();
    format!("{group}{ticks}-{}.wosl", wosnext::digest_hex(sum))
}

impl Candidate {
    /// Serialize comparisons and publication across games. Only an intact,
    /// correctly named command tape for this build/route/class can beat us.
    pub(super) fn keep(self) -> Result<bool> {
        let dir = &self.dir;
        fs::create_dir_all(dir)?;
        let _lock = writer::own(dir)?;
        let key = group(&self.build, self.route, self.parts);
        let mut previous = vec![];
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let filename = entry.file_name();
            let Some(filename) = filename.to_str() else {
                continue;
            };
            if !filename.starts_with(&key)
                || !filename.ends_with(".wosl")
                || !entry.file_type()?.is_file()
            {
                continue;
            }
            let Ok(bytes) = bounded(entry.path(), 224 + 24 * LONGEST_TICKS) else {
                continue;
            };
            let Ok(old) = local_tape::decode(&bytes, LONGEST_TICKS) else {
                continue;
            };
            if group(&old.build, old.route, old.parts) == key
                && name(&key, old.elapsed, &bytes) == filename
            {
                previous.push((old.elapsed, entry.path()));
            }
        }
        previous.sort_unstable();
        if previous
            .first()
            .is_some_and(|(ticks, _)| *ticks <= self.elapsed)
        {
            return Ok(false);
        }
        let mut inputs = Vec::with_capacity(self.prefix.len);
        for page in &self.prefix.pages {
            inputs.extend_from_slice(&page.inputs);
        }
        let bytes = local_tape::encode(
            &self.build,
            self.prefix.origin,
            self.route,
            self.elapsed,
            self.parts,
            &inputs,
        )?;
        let path = dir.join(name(&key, self.elapsed, &bytes));
        if path.try_exists()? {
            return Err("local run path already occupied by an invalid recording".into());
        }
        file::put(&path, &bytes)?;
        file::settle(dir)?;
        // Retain the previous best too. Never prune on a failed publication.
        for (_, old) in previous.into_iter().skip(1) {
            if let Err(e) = fs::remove_file(&old) {
                eprintln!("local run cleanup: {e}");
            }
        }
        Ok(true)
    }
}
