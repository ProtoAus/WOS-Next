// SPDX-License-Identifier: GPL-2.0-or-later
//! QA interchange: seed once, consume wire input only from then on. No position correction.
use crate::{pack::*, play::*, scene::V};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Write},
};
/// The number World of Surf 0.2.22 records for Surf on this movement.
const SURF: i32 = 26;
#[derive(Clone, Copy)]
pub struct Move {
    p: f32,
    y: f32,
    buttons: i32,
    moves: V,
}
pub struct Replay {
    pub start: Player,
    carried: [f32; 14],
    pub inputs: Vec<Move>,
    version: i32,
    track: usize,
    leg: usize,
    start_segment: usize,
}
/// What the mover keeps between ticks, from the names a recording's `seed` line
/// gives it: the order of `motion_carried`. FTE counts every change of posture
/// down from 1000 ms, and the push of a climb is 50 u/s.
fn carried(fields: &[&str]) -> Result<[f32; 14]> {
    let get = |name: &str, default: f32| -> Result<f32> {
        let Some(x) = fields
            .iter()
            .find_map(|s| s.strip_prefix(name)?.strip_prefix('='))
        else {
            return Ok(default);
        };
        let x = x.parse::<f32>()?;
        check(x.abs() <= 32768., "recording bound")?;
        Ok(x)
    };
    let held = get("oldbuttons", 0.)? as u32;
    let (jump, duck) = (held & 2 != 0, held & 8 != 0);
    let time = get("ducktime", 0.)?;
    let low = get("ducked", 0.)?;
    let [standing, lowering, down, rising] = [0., 1., 2., 3.];
    let (posture, left) = if get("ducking", 0.)? != 0. {
        let (posture, whole) = if duck {
            (lowering, 400.)
        } else {
            (rising, 200.)
        };
        (posture, f32::max(0., whole - (1000. - time)))
    } else if low != 0. {
        (down, if time > 0. { 200. } else { 0. })
    } else {
        (standing, 0.)
    };
    let grip = get("surfacefriction", 1.)?;
    Ok([
        if grip > 0. { grip } else { 1. },
        posture,
        left,
        low,
        (jump as u32 | (duck as u32) << 1) as f32,
        get("stamina", 0.)?,
        get("srcladder", 0.)?,
        get("ladnx", 0.)?,
        get("ladny", 0.)?,
        get("ladnz", 0.)?,
        get("landticks", 32767.)?.clamp(0., 32767.),
        get("wjtime", 0.)?.max(0.),
        get("wjx", 0.)? / 50.,
        get("wjy", 0.)? / 50.,
    ])
}
impl Replay {
    pub fn read(path: &str, level: &str) -> Result<Self> {
        let replay = Self::read_any(path, level)?;
        check(
            [18, 24, SURF].contains(&replay.version),
            "unsupported mover version",
        )?;
        if replay.version != SURF {
            eprintln!(
                "Legacy v{} input on the P3046 mover: paths and teleports can differ. Diagnostic playback only, not verification.",
                replay.version
            );
        }
        Ok(replay)
    }
    /// Commands of a recording by any mover, also one that this game never had.
    pub(crate) fn read_any(path: &str, level: &str) -> Result<Self> {
        // The observer CSV is comparison data, never a playback source. For compatibility
        // with the QA runner a CSV argument names the adjacent actual recording.
        let rec = std::path::Path::new(path).with_extension("rec");
        let file = File::open(rec)?;
        check(file.metadata()?.len() <= 64 << 20, "recording too large")?;
        let mut start = None;
        let mut mover = [0.; 14];
        let (mut track, mut leg, mut start_segment) = (0, 0, 0);
        let mut version = None;
        let mut map = false;
        let mut clock = false;
        let mut inputs = Vec::new();
        let mut pending: Option<(i32, Move)> = None;
        // Use packet horizons, including the pause that ends a joined segment. In particular,
        // neither recorded positions nor the observer's tick count enter this calculation.
        let advance =
            |pending: &mut Option<(i32, Move)>, mt: i32, inputs: &mut Vec<Move>| -> Result<()> {
                if let Some((old, m)) = pending.take() {
                    let n = mt.checked_sub(old).ok_or("bad input clock")?;
                    check(
                        (0..=16).contains(&n) && inputs.len() < 1_000_000,
                        "invalid tick duration",
                    )?;
                    inputs.extend(std::iter::repeat_n(m, n as usize));
                }
                Ok(())
            };
        for line in BufReader::new(file).split(b'\n') {
            let row = line?;
            let tag = row.split(|&b| b == b' ').next().unwrap_or_default();
            if !matches!(
                tag,
                b"map"
                    | b"movetickrate"
                    | b"pmpin"
                    | b"seed"
                    | b"in"
                    | b"inend"
                    | b"pause"
                    | b"track"
                    | b"leg"
                    | b"startseg"
            ) {
                continue;
            }
            let parts = std::str::from_utf8(&row)?
                .split_ascii_whitespace()
                .collect::<Vec<_>>();
            let field = |i: usize| parts.get(i).copied().ok_or("missing recording field");
            let num = |i| -> Result<f32> {
                let x = field(i)?.parse::<f32>()?;
                check(x.abs() <= 65536., "recording bound")?;
                Ok(x)
            };
            let v = |i: usize| -> Result<V> { Ok([num(i)?, num(i + 1)?, num(i + 2)?]) };
            match tag {
                b"map" => {
                    check(
                        !map && field(1)? == level,
                        "recording is for a different map or has duplicate map tags",
                    )?;
                    map = true;
                }
                b"movetickrate" => clock = num(1)? == 0.015,
                b"track" => track = field(1)?.parse()?,
                b"leg" => leg = field(1)?.parse()?,
                b"startseg" => start_segment = field(1)?.parse()?,
                b"pmpin" => {
                    version = parts
                        .iter()
                        .find_map(|s| s.strip_prefix("pmsrcver="))
                        .and_then(|s| s.parse::<i32>().ok())
                }
                b"seed" if start.is_none() => {
                    mover = carried(&parts)?;
                    start = Some(Player {
                        pos: v(1)?,
                        vel: v(4)?,
                        grounded: num(7)? as i32,
                        ducked: (mover[3] != 0.) as i32,
                        eye: 64.,
                        ..Default::default()
                    })
                }
                // Pause mt is the last packet's *start*. Its fourth field is the completed tick clock.
                b"pause" => {
                    let count = field(3)?
                        .parse::<usize>()?
                        .checked_sub(inputs.len())
                        .ok_or("backward pause clock")?;
                    check(
                        count <= 16 && inputs.len() < 1_000_000,
                        "invalid joined horizon",
                    )?;
                    let (_, m) = pending.take().ok_or("missing pause input")?;
                    inputs.extend(std::iter::repeat_n(m, count));
                }
                b"inend" => advance(&mut pending, field(1)?.parse()?, &mut inputs)?,
                b"in" => {
                    let mt = field(2)?.parse()?;
                    advance(&mut pending, mt, &mut inputs)?;
                    let angle = |i| -> Result<f32> {
                        let short = (num(i)? as f64 * (65536. / 360.) + 0.5).floor() as i32 as i16;
                        Ok(short as f32 * (360. / 65536.))
                    };
                    let bits = field(10)?.parse::<i32>()?;
                    let buttons = ((bits & 1) << 1) | ((bits & 2) << 2) | ((bits & 4) << 5);
                    pending = Some((
                        mt,
                        Move {
                            moves: v(4)?.map(f32::trunc),
                            buttons,
                            p: angle(7)?,
                            y: angle(8)?,
                        },
                    ));
                }
                _ => {}
            }
        }
        check(
            map && clock && pending.is_none() && !inputs.is_empty(),
            "expected complete 15ms inputs for this map",
        )?;
        let version = version.ok_or("missing movement version")?;
        let start = start.ok_or("missing seed")?;
        Ok(Self {
            start,
            carried: mover,
            inputs,
            version,
            track,
            leg,
            start_segment,
        })
    }
    pub fn prepare(&self, g: &mut Game) -> Result<()> {
        if g.course.is_some() {
            let single = self.leg != 0 || self.track != 0;
            g.place(self.track, self.leg.max(1), single)?;
        }
        Ok(())
    }
    /// The route this recording was made on.
    #[cfg(any(local_replay_only, test))]
    pub(crate) fn route(&self) -> (usize, usize) {
        (self.track, self.leg)
    }
    #[cfg(any(local_replay_only, test))]
    pub(crate) fn version(&self) -> i32 {
        self.version
    }
    pub fn apply(&self, i: usize, g: &mut Game) {
        let cmd = self.command(i, g);
        g.step(cmd);
    }
    pub(crate) fn seed(&self, g: &mut Game) {
        g.restart();
        g.player = self.start;
        g.prev = self.start;
        // Free play keeps its own mover; it starts from the pose alone.
        if g.surf.is_none() && !record::start(&self.start, &self.carried) {
            eprintln!("The mover refused this recording's start state; its path will differ.");
        }
        g.reset_readouts(Some((self.track, self.start_segment)));
    }
    /// After seed(), without starting over at the first command.
    #[cfg(any(local_replay_only, test))]
    pub(crate) fn apply_seeded(&self, i: usize, g: &mut Game) {
        let cmd = self.input(i, g);
        g.step(cmd);
    }
    fn command(&self, i: usize, g: &mut Game) -> Cmd {
        if i == 0 {
            self.seed(g);
        }
        self.input(i, g)
    }
    fn input(&self, i: usize, g: &mut Game) -> Cmd {
        let m = self.inputs[i];
        g.player.pitch = m.p;
        g.player.yaw = m.y;
        let [forward, side, up] = m.moves;
        Cmd {
            forward,
            side,
            up,
            jump: (m.buttons >> 1) & 1,
            duck: (m.buttons >> 3) & 1,
            walk: (m.buttons >> 7) & 1,
            noclip: 0,
            version: self.version,
            ..g.cmd
        }
    }
    pub fn dump(&self, g: &mut Game) -> Result<()> {
        self.prepare(g)?;
        fs::create_dir_all("logs")?;
        let mut out = BufWriter::new(File::create("logs/ticks.csv")?);
        let mut raw = BufWriter::new(File::create("logs/ticks-before.csv")?);
        for csv in [&mut raw, &mut out] {
            writeln!(
                csv,
                "tick,x,y,z,vx,vy,vz,ground,ducked,eye,teleports,speed,board,nx,ny,nz,ivx,ivy,ivz,grade,kept,loss,cost,angle"
            )?;
        }
        let mut events = BufWriter::new(File::create("logs/boarding.txt")?);
        let mut hud = BufWriter::new(File::create("logs/hud.csv")?);
        writeln!(hud, "tick,speed,energy,enter,leave")?;
        let mut count = 0;
        let mut graded = 0;
        for i in 0..self.inputs.len() {
            // Observe both sides of the same trigger pass. Neither observation
            // is used as input to the next tick; the live player advances once.
            let cmd = self.command(i, g);
            let mut before = Player::default();
            g.step_observed(cmd, Some(&mut before), false);
            count += (g.player.normal != [0.; 3]) as usize;
            let bd = g.board.unwrap_or_default();
            let mut enter = String::new();
            let mut leave = String::new();
            if bd.at == g.time() {
                graded += 1;
                enter = readout(bd.energy);
                writeln!(
                    events,
                    "enter {i} h={} E={}",
                    bd.horizontal, bd.absolute_energy
                )?;
            }
            if let Some((at, h, relative, e)) = g.leave
                && at == g.time()
            {
                leave = readout(relative);
                if let Some(e) = e {
                    writeln!(events, "leave {i} h={h} E={e}")?;
                } else {
                    writeln!(events, "leave {i} h={h} E=--")?;
                }
            }
            writeln!(
                hud,
                "{i},{},{},{enter},{leave}",
                readout(Some(g.speed())),
                readout(g.relative_energy(g.cmd.gravity))
            )?;
            for (csv, p) in [(&mut raw, before), (&mut out, g.player)] {
                let [x, y, z] = p.pos;
                let [vx, vy, vz] = p.vel;
                let [a, b, c] = p.normal;
                let [u, v, w] = p.incoming;
                let hit = (p.normal != [0.; 3]) as usize;
                writeln!(
                    csv,
                    "{i},{x},{y},{z},{vx},{vy},{vz},{},{},{},{},{},{hit},{a},{b},{c},{u},{v},{w},{},{},{},{},{}",
                    p.grounded,
                    p.ducked,
                    p.eye,
                    p.teleports,
                    p.speed(),
                    bd.grade,
                    bd.kept,
                    bd.loss,
                    bd.cost,
                    bd.angle
                )?;
            }
        }
        raw.flush()?;
        out.flush()?;
        events.flush()?;
        hud.flush()?;
        if g.course.is_some() {
            println!("{}", g.course_label);
        }
        println!(
            "{} ticks; {count} raw contacts; {graded} board events; {} teleports; logs/ticks.csv logs/ticks-before.csv logs/hud.csv",
            self.inputs.len(),
            g.player.teleports
        );
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod flight;
#[cfg(all(test, feature = "checker"))]
mod stage_tests;

/// Diagnostic only. The QA flights begin in motion, not at a legal reset.
/// Their seeds must never reach wos-check or produce an accepted tape.
#[test]
#[ignore = "requires local Anubis fixtures, zones and the private movement QA pack"]
fn seeded_main_and_stage_flights_cross_the_course_in_order() -> Result<()> {
    use crate::{course::Course, maps, paths};
    use wosnext::commands::Route;
    let _guard = MOVER.lock().unwrap();
    let level = "surf_anubis";
    let mut g = Game::new(MAP, None)?;
    g.points = maps::viewpoints(&maps::open(level)?)?;
    let course = Course::load(&paths::maps(), level)?;
    g.cmd.maxvelocity = course.max_velocity();
    g.course = Some(course);
    // Zero-based boundary ticks measured on this fixed replay pack. Also
    // catch early END or a missing handover even if the final pose agrees.
    for (id, expected) in [
        ("r03", [849, 1910, 3761]),
        ("r08", [843, 1925, 2936]),
        ("r10", [853, 1945, 2966]),
    ] {
        let replay = Replay::read(&format!(".local/qa/pack-0.2.22/{id}.rec"), level)?;
        assert_eq!((replay.track, replay.leg, replay.version), (0, 0, SURF));
        replay.prepare(&mut g)?;
        let mut boundaries = vec![];
        let mut departure = None;
        for i in 0..replay.inputs.len() {
            let prev = g.course.as_ref().unwrap().attempt();
            replay.apply(i, &mut g);
            let course = g.course.as_ref().unwrap();
            let now = course.attempt();
            if !prev.running() && now.running() {
                departure = Some(i);
            }
            if let Some((stage, _)) = now.stage_done(&prev) {
                boundaries.push((stage, i));
            }
            if Route::MAIN.finished(prev.running(), course)? {
                let ticks = i - departure.unwrap();
                assert_eq!(now.clock().unwrap(), ticks as f64 * f64::from(g.cmd.dt));
                assert_eq!(departure, Some(0));
                assert_eq!(replay.inputs.len(), i + 1);
                break;
            }
        }
        assert!(
            g.course.as_ref().unwrap().finished(),
            "{id}: {boundaries:?}"
        );
        assert_eq!(
            boundaries,
            [(1, expected[0]), (2, expected[1]), (3, expected[2])],
            "{id}"
        );
    }
    // These two stage flights are also seeded. They exercise the real map's
    // Handover boundary but cannot substitute for an independent reset.
    let route = Route::stage(2)?;
    for (id, expected) in [("r01", 967), ("r02", 979)] {
        let replay = Replay::read(&format!(".local/qa/pack-0.2.22/{id}.rec"), level)?;
        // The legacy format uses a zero-based HUD segment and one-based leg.
        assert_eq!((replay.track, replay.start_segment, replay.leg), (0, 1, 2));
        g.course.as_mut().unwrap().reset();
        replay.prepare(&mut g)?;
        let mut ticks = 0;
        for i in 0..replay.inputs.len() {
            let running = g.course.as_ref().unwrap().attempt().running();
            replay.apply(i, &mut g);
            let c = g.course.as_ref().unwrap();
            ticks += u32::from(running);
            if route.finished(running, c)? {
                assert!(c.attempt().handed_over());
                assert_eq!(
                    c.attempt().clock(),
                    Some(f64::from(ticks) * f64::from(g.cmd.dt))
                );
                assert_eq!((i, ticks), (expected, expected as u32), "{id}");
                break;
            }
        }
        assert!(g.course.as_ref().unwrap().finished(), "{id}");
    }
    Ok(())
}
