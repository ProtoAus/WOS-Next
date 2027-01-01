// SPDX-License-Identifier: GPL-2.0-or-later
//! A public line is a read-only sequence of poses. It never runs commands,
//! takes over a watch, or opens the Finder. Fetch and mark off the render thread.
use super::{
    marks::{Marker, Moment},
    *,
};
use crate::play::tas;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use wosnext::labfeed::{self, Batch};

type Leg = (usize, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recording {
    #[cfg_attr(not(feature = "menu-web"), allow(dead_code))]
    Ranked {
        id: u32,
        parent: bool,
        ticks: u32,
        ms: u64,
    },
    Tas {
        id: usize,
        ticks: usize,
    },
}

/// Snapshot on the click, not the row occupying that place after a refresh.
pub struct Choice {
    pub recording: Recording,
    pub leg: Leg,
    pub place: usize,
    pub player: String,
    pub map: String,
}

impl Recording {
    pub fn colour(self, lines: &Demolines, leg: Leg) -> Option<V> {
        lines
            .shows(Which::Public(self, leg))
            .map(|i| lines.colour(i, None))
    }
    fn seconds(self) -> f64 {
        match self {
            Self::Ranked { ms, .. } => ms as f64 / 1000.,
            Self::Tas { ticks, .. } => ticks as f64 * STEP.as_secs_f64(),
        }
    }
    fn load(self, map: &str, leg: Leg) -> Result<Trace> {
        let samples = match self {
            Self::Tas { id, ticks } => tas::public_run(map, leg, id, ticks)?,
            #[cfg(feature = "menu-web")]
            Self::Ranked {
                id,
                parent,
                ticks,
                ms,
            } => {
                let bytes = crate::menu_web::replay(id)?;
                tas::rec::read(
                    &bytes,
                    map,
                    leg,
                    ticks as usize,
                    Some(tas::rec::Ranked { parent, ms }),
                )?
            }
            #[cfg(not(feature = "menu-web"))]
            Self::Ranked { .. } => return Err("Public boards are disabled.".into()),
        };
        Ok(Trace::from_samples(samples))
    }
}

struct Trace {
    points: Vec<Point>,
    marks: Vec<Mark>,
    level: f32,
}
impl Trace {
    fn from_samples(samples: Batch) -> Self {
        let mut marker = Marker::default();
        let mut points = vec![];
        let mut level = 0.;
        let last = samples.lead.len() - 1;
        for (i, d) in samples.lead.iter().enumerate() {
            let m = Moment {
                tick: i as u32,
                pos: d.pos,
                vel: d.vel,
                grounded: d.flags & labfeed::GROUND != 0,
                ramp: d.flags & labfeed::BOARD != 0,
                jump: d.flags & labfeed::JUMP != 0,
                apart: i == 0 || d.flags & labfeed::CUT != 0,
                loaded: false,
                gravity: 800.,
                dt: STEP.as_secs_f32(),
            };
            if i == 0 {
                level = m.pos[2] + dot(m.vel, m.vel) / (2. * m.gravity);
            }
            marker.add(m);
            if m.apart || i % 2 == 0 || i == last {
                points.push(Point {
                    pos: m.pos,
                    tick: i as f32,
                    apart: m.apart,
                });
            }
        }
        Self {
            points,
            marks: marker.marks,
            level,
        }
    }
}

pub(super) struct Download {
    which: Which,
    pub(super) cancelled: bool,
    rx: Receiver<std::result::Result<Trace, String>>,
}

impl Game {
    pub(crate) fn public_demoline(&mut self, choice: Choice) -> Result<()> {
        check(
            choice.map.eq_ignore_ascii_case(&self.times.map),
            "This board belongs to another map.",
        )?;
        let which = Which::Public(choice.recording, choice.leg);
        let lines = &mut self.demolines;
        if let Some(i) = lines.shows(which) {
            lines.lines.remove(i);
            if let Some(job) = &mut lines.download
                && job.which == which
            {
                job.cancelled = true;
            }
        } else {
            check(self.tas.allowed, "Public recordings are offline.")?;
            check(
                lines.lines.len() < MOST,
                "8 lines is the limit; hide one first",
            )?;
            lines.lines.push(Demoline {
                which,
                name: choice.player,
                place: choice.place,
                time: Time {
                    leg: choice.leg,
                    seconds: choice.recording.seconds(),
                    ..Time::default()
                },
                points: vec![],
                marks: vec![],
                level: 0.,
                at: None,
                looked: lines.lines.len() as u32 * 2,
                flying: None,
            });
        }
        lines.touch();
        Ok(())
    }
}

impl Demolines {
    /// The selected rows are also the queue. Hide/clear can drop a queued
    /// entry for free; drain at most one outstanding request even on retries.
    pub(super) fn poll_public(&mut self, map: &str) -> Option<String> {
        if let Some(job) = &self.download {
            let result = match job.rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => Err("Replay reader stopped.".into()),
            };
            let job = self.download.take().unwrap();
            if job.cancelled {
                return None;
            }
            let i = self.shows(job.which)?;
            self.touch();
            return match result {
                Ok(trace) => {
                    let line = &mut self.lines[i];
                    line.level = trace.level;
                    line.marks = trace.marks;
                    line.points = trace.points;
                    None
                }
                Err(why) => {
                    self.lines.remove(i);
                    Some(format!("No demoline: {why}"))
                }
            };
        }
        let (i, recording, leg) =
            self.lines
                .iter()
                .enumerate()
                .find_map(|(i, l)| match l.which {
                    Which::Public(r, leg) if !l.ready() => Some((i, r, leg)),
                    _ => None,
                })?;
        let which = self.lines[i].which;
        let map = map.to_ascii_lowercase();
        let (tx, rx) = mpsc::channel();
        if std::thread::Builder::new()
            .name("demoline".into())
            .spawn(move || {
                let _ = tx.send(recording.load(&map, leg).map_err(|e| e.to_string()));
            })
            .is_err()
        {
            self.lines.remove(i);
            self.touch();
            return Some("Could not start replay reader.".into());
        }
        self.download = Some(Download {
            which,
            rx,
            cancelled: false,
        });
        None
    }
}

#[cfg(test)]
mod tests;
