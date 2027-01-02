// SPDX-License-Identifier: GPL-2.0-or-later
//! For the operator: fly recordings of the original World of Surf again with
//! this game's movement and timer, to see on which maps a time from here may
//! stand beside the original ones. Once a second the rider is put back on the
//! recorded line, because a hair's breadth at one ramp is a mile at the end.
use super::{Game, Route, open};
use crate::{
    course::{Attempt, Course},
    pack::{Result, bounded},
    replay::Replay,
};
use std::{fmt, path::Path};

/// Commands between two corrections.
const SECOND: usize = 67;
/// What became of one recording.
struct Flight {
    official: usize,
    ours: std::result::Result<usize, &'static str>,
    seconds: usize,
    /// Seconds that ended more than one unit, and more than 16 units away.
    off: [usize; 2],
    /// The first command of the worst second, and how far it ended away.
    worst: (usize, f32),
    version: i32,
    /// What this game's own clock said at the start and at the finish.
    clock: [f64; 2],
    /// The finish by the timer alone, on the recorded places.
    timer: Option<usize>,
}

impl fmt::Display for Flight {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let same = self.ours == Ok(self.official);
        write!(
            f,
            "{} official={} ",
            if same { "same" } else { "other" },
            self.official
        )?;
        match self.ours {
            Ok(n) => write!(f, "ours={n}")?,
            Err(why) => write!(f, "ours=none({why})")?,
        }
        write!(
            f,
            " seconds={} off1={} off16={} worst={:.1}@{} mover={} clock={}/{} timer={:?}",
            self.seconds,
            self.off[0],
            self.off[1],
            self.worst.1,
            self.worst.0,
            self.version,
            self.clock[0],
            self.clock[1],
            self.timer
        )
    }
}

/// Where the original had the rider at each tick, and the tick of its finish.
fn places(path: &str) -> Result<(Vec<(f64, [f32; 6])>, usize)> {
    let bytes = bounded(path, 64 << 20)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut out = vec![];
    let mut end = None;
    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        let first = words.next().unwrap_or_default();
        if first == "end" {
            end = words.next().and_then(|n| n.parse().ok());
        } else if let Ok(time) = first.parse::<f64>() {
            let mut at = [0.; 6];
            for x in &mut at {
                *x = words.next().unwrap_or_default().parse()?;
            }
            out.push((time, at));
        }
    }
    Ok((out, end.ok_or("no finish in this recording")?))
}

fn fly(g: &mut Game, path: &str, map: &str) -> Result<Flight> {
    let run = Replay::read_any(path, map)?;
    let (places, official) = places(path)?;
    let (track, leg) = run.route();
    // A stage is timed from leaving its own box to entering the next one.
    let stage = (leg > 0)
        .then(|| Route::stage(leg.try_into()?))
        .transpose()?;
    g.place(track, leg.max(1), track != 0 || leg > 0)?;
    let over = |before: &Attempt, c: &Course| match &stage {
        Some(stage) => stage.time(before, c).is_some(),
        None => c.finished(),
    };
    let start = run.start;
    let mut flight = Flight {
        official,
        ours: Err("unfinished"),
        seconds: 0,
        off: [0; 2],
        worst: (0, 0.),
        version: run.version(),
        clock: [-1.; 2],
        timer: None,
    };
    // The original starts its clock where the rider has just left the box.
    let split = places.partition_point(|p| p.0 < -0.004);
    let spot = g.player;
    run.seed(g);
    // Maps name whoever stands in a start and ask for that name on the way.
    if let Some(world) = g.surf.as_mut() {
        let before = places[..split].iter().map(|(_, at)| {
            let mut p = start;
            p.pos.copy_from_slice(&at[..3]);
            p.vel.copy_from_slice(&at[3..]);
            p
        });
        for p in std::iter::repeat_n(spot, 134).chain(before) {
            world.seen(p, 0.015);
        }
    }
    // The last place on record may be rounded out of the box: then an earlier one.
    let course = g.course.as_mut().unwrap();
    let armed = course.attempt();
    let started = places[..split].iter().rev().take(100).any(|(_, at)| {
        let mut inside = start;
        inside.pos.copy_from_slice(&at[..3]);
        inside.vel.copy_from_slice(&at[3..]);
        course.restore(armed);
        course.tick(&inside, &start, 0.015);
        course.attempt().running()
    });
    if !started {
        flight.ours = Err("no start");
        return Ok(flight);
    }
    let clock = |g: &Game| {
        let a = g.course.as_ref().unwrap().attempt();
        a.clock().map_or(-1., |t| t / f64::from(0.015f32))
    };
    flight.clock[0] = clock(g);
    flight.timer = {
        let course = g.course.as_mut().unwrap();
        let armed = course.attempt();
        let mut last = start;
        let mut tick = None;
        // The finish itself is not on record: one more step the same way.
        let mut line: Vec<_> = places[split..].iter().map(|p| p.1).collect();
        for _ in 0..2 {
            let mut end = line[line.len() - 1];
            for k in 0..3 {
                end[k] += end[k + 3] * 0.015;
            }
            line.push(end);
        }
        for (i, at) in line.iter().enumerate() {
            let mut next = last;
            next.pos.copy_from_slice(&at[..3]);
            next.vel.copy_from_slice(&at[3..]);
            // Further than anybody flies in a tick: the original teleported.
            let far = (0..3).any(|k| (next.pos[k] - last.pos[k]).abs() > 64.);
            next.teleports += i32::from(far);
            let before = course.attempt();
            if i > 0 {
                course.tick(&last, &next, 0.015);
            }
            last = next;
            if over(&before, course) {
                // By the recorded time: a tick without a place still counts.
                let known = i.min(places.len() - split - 1);
                let time = places[split + known].0 - places[split].0;
                tick = Some((time / 0.015).round() as usize + i - known);
                break;
            }
        }
        course.restore(armed);
        tick
    };
    let begun = places.get(split).ok_or("no places")?.0;
    for i in 0..run.inputs.len() {
        let before = g.course.as_ref().unwrap().attempt();
        run.apply_seeded(i, g);
        if over(&before, g.course.as_ref().unwrap()) {
            flight.ours = Ok(i + 1);
            flight.clock[1] = clock(g);
            break;
        }
        // By time as well: a tick can be missing among the places.
        let now = begun + (i + 1) as f64 * 0.015;
        let near = places.partition_point(|p| p.0 < now - 0.0075);
        if (i + 1) % SECOND == 0
            && let Some((time, at)) = places.get(near)
            && (time - now).abs() < 0.0075
        {
            let away = (0..3)
                .map(|k| (at[k] - g.player.pos[k]).powi(2))
                .sum::<f32>()
                .sqrt();
            flight.seconds += 1;
            for (n, limit) in flight.off.iter_mut().zip([1., 16.]) {
                *n += usize::from(away > limit);
            }
            if away > flight.worst.1 {
                flight.worst = (i + 2 - SECOND, away);
            }
            g.player.pos = at[..3].try_into()?;
            g.player.vel = at[3..].try_into()?;
        }
    }
    Ok(flight)
}

pub(super) fn compare(maps: &Path, name: &str, files: &[String]) -> Result<()> {
    let (_, mut g) = open(maps, name)?;
    for file in files {
        match fly(&mut g, file, name) {
            Ok(flight) => println!("{name} {flight} {file}"),
            Err(why) => println!("{name} unreadable ({why}) {file}"),
        }
    }
    Ok(())
}
