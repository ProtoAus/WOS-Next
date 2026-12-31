// SPDX-License-Identifier: GPL-2.0-or-later
//! Offline route experiment, not a claim of online play. The format has
//! no supplied player state, timer seed, rules, file paths or placement events.
use crate::{
    Result, check,
    course::{Attempt, Course, Kind},
    digest,
    simulation::{Cmd, Player},
};

pub const MAP: &str = "surf_anubis";
pub const BSP_HASH: &str = "421fe7f8c75dd7038b692aae5d3d5c51416bef626b88bb0f30d7329326d0a5fd";

/// A map whose runs can be checked: its exact file and the stages of its main
/// route. A map in one piece has one, and no stage to be flown by itself.
#[derive(Debug, PartialEq, Eq)]
pub struct Map {
    pub name: &'static str,
    pub hash: &'static str,
    pub stages: u32,
}

const fn map(name: &'static str, stages: u32, hash: &'static str) -> Map {
    Map { name, hash, stages }
}

/// The place in this list is written in every recording: only add at the end.
#[rustfmt::skip]
pub static MAPS: [Map; 6] = [
    map(MAP, 3, BSP_HASH),
    map("surf_boreas", 1, "497fca04cab95e076b1c46f30d044d96e76026027062f16005a23ad0804378a0"),
    map("surf_demise", 1, "0c84a649c1afabb720dda6eac123fe9a20795207b01594246187e33a9ed1f883"),
    map("surf_tensor2", 8, "18ec6f115ad3a9844984e7bafef7c9dfe3d365b55e1aafdd4f9ba8451dd17a5e"),
    map("surf_null", 1, "495cfa063488f1584affba8f052f1891f932667aabb0336080478239bf04e567"),
    map("surf_garden", 10, "fcde9ad2404cc42bbf6263cd42074f1fc6e11c06bb32000b305a416ce9c6cc9c"),
];

impl Map {
    pub fn named(name: &str) -> Option<&'static Self> {
        MAPS.iter().find(|m| m.name.eq_ignore_ascii_case(name))
    }

    pub fn has(&self, route: Route) -> Result<()> {
        check(
            route == Route::MAIN || (self.stages > 1 && route.0 <= self.stages),
            "this map has no such stage",
        )
    }
}

// One route of one map. V1 did not name a route, and the first V2 recordings
// only knew the first map: its number is zero, so they still say the same. The
// byte between the two is where a longer line of input begins, zero if there is
// nothing before the route's own start.
const MAGIC: &[u8; 8] = b"WOSCMD02";
const CONTRACT: &str = env!("COURSE_ID");
const HEADER: usize = 36;
const FRAME: usize = 24;
const CHECKSUM: usize = 32;
pub const MAX_TICKS: usize = 60_000;
pub const MAX_BYTES: usize = HEADER + FRAME * MAX_TICKS + CHECKSUM;
/// Hard ceiling for explicitly configured, long segmented captures (4 hours).
pub const LONGEST_TICKS: usize = 960_000;

pub fn byte_limit(max_ticks: usize) -> Result<usize> {
    check(
        (2..=LONGEST_TICKS).contains(&max_ticks),
        "invalid recording limit",
    )?;
    Ok(HEADER + FRAME * max_ticks + CHECKSUM)
}

#[derive(Clone, Copy)]
pub(crate) struct Header {
    pub map: &'static Map,
    pub route: Route,
    pub from: Option<Route>,
    pub count: usize,
    pub elapsed_ticks: u32,
}

impl Header {
    pub fn validate(self, max_ticks: usize) -> Result<()> {
        byte_limit(max_ticks)?;
        self.map.has(self.route)?;
        self.map.has(self.from.unwrap_or(self.route))?;
        check(
            (2..=max_ticks).contains(&self.count),
            "invalid command count",
        )?;
        check(
            (1..self.count).contains(&(self.elapsed_ticks as usize)),
            "invalid clock",
        )
    }

    fn parse(bytes: &[u8; HEADER], max_ticks: usize) -> Result<Self> {
        check(&bytes[..8] == MAGIC, "unknown recording format")?;
        check(
            &bytes[8..24] == CONTRACT.as_bytes(),
            "wrong simulation revision",
        )?;
        let leg = u32::from_le_bytes(bytes[32..36].try_into()?);
        let parsed = Self {
            map: MAPS.get(leg as usize >> 16).ok_or("unknown map")?,
            from: match leg >> 8 & 0xff {
                0 => None,
                FROM_MAIN => Some(Route::MAIN),
                n => Some(Route(n)),
            },
            count: u32::from_le_bytes(bytes[24..28].try_into()?) as usize,
            elapsed_ticks: u32::from_le_bytes(bytes[28..32].try_into()?),
            route: Route(leg & 0xff),
        };
        parsed.validate(max_ticks)?;
        Ok(parsed)
    }
}

/// Post-device, pre-movement input. Preserve f32 bits, including fractional
/// stick positions. No angle quantization until the actual movement step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    axes: [f32; 3],
    pitch: f32,
    yaw: f32,
    buttons: u8,
}

/// Not a movement key: the restart key, before this command. Where that leads
/// is up to the course. Only in a line that is longer than its route.
const RESTART: u8 = 8;
const FROM_MAIN: u32 = 0xff;

impl Input {
    pub fn capture([pitch, yaw]: [f32; 2], c: &Cmd) -> Result<Self> {
        check(
            [c.jump, c.duck, c.walk].iter().all(|v| matches!(v, 0 | 1)),
            "invalid button",
        )?;
        check(c.noclip == 0, "noclip")?;
        Self::new(
            [c.forward, c.side, c.up],
            pitch,
            yaw,
            (c.jump | c.duck << 1 | c.walk << 2) as u8,
        )
    }

    fn new(axes: [f32; 3], pitch: f32, yaw: f32, buttons: u8) -> Result<Self> {
        // The two planar speeds are configurable, and can include stick
        // fractions. Vertical movement is a pair of digital buttons only.
        check(
            axes[0].abs() <= 32_000.
                && axes[1].abs() <= 32_000.
                && matches!(axes[2], -450. | 0. | 450.),
            "invalid axis",
        )?;
        check(pitch.abs() <= 89. && yaw.abs() <= 360., "invalid view")?;
        check(buttons < 2 * RESTART, "unknown buttons")?;
        Ok(Self {
            axes,
            pitch,
            yaw,
            buttons,
        })
    }

    fn within(self, header: &Header) -> Result<Self> {
        check(header.from.is_some() || !self.restarts(), "unknown buttons")?;
        Ok(self)
    }

    pub fn after_restart(self) -> Self {
        Self {
            buttons: self.buttons | RESTART,
            ..self
        }
    }

    pub fn restarts(self) -> bool {
        self.buttons & RESTART != 0
    }

    pub fn apply(self, p: &mut Player, c: &mut Cmd) {
        [c.forward, c.side, c.up] = self.axes;
        p.pitch = self.pitch;
        p.yaw = self.yaw;
        c.jump = i32::from(self.buttons & 1);
        c.duck = i32::from(self.buttons >> 1 & 1);
        c.walk = i32::from(self.buttons >> 2 & 1);
    }

    fn decode(bytes: &[u8; FRAME], header: &Header) -> Result<Self> {
        let words = bytes.as_chunks::<4>().0;
        let [x, y, z, pitch, yaw] = std::array::from_fn(|i| f32::from_le_bytes(words[i]));
        check(bytes[21..] == [0; 3], "reserved command bits")?;
        Self::new([x, y, z], pitch, yaw, bytes[20])?.within(header)
    }
}

/// Route is a selector into trusted course data, never a spawn or timer seed.
/// In particular a standalone first stage is not a short main run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route(u32);

impl Route {
    pub const MAIN: Self = Self(0);

    pub fn stage(n: u32) -> Result<Self> {
        check((1..FROM_MAIN).contains(&n), "invalid stage")?;
        Ok(Self(n))
    }

    pub fn start(self) -> usize {
        self.0.max(1) as usize
    }

    pub fn at_start(self, course: &Course) -> bool {
        let a = course.attempt();
        course.waiting() && a.single() == (self != Self::MAIN) && a.leg() == (0, self.start())
    }

    /// True only on the first eligible finish. Handover names the stage just
    /// completed; the *next* step could already start timing another one.
    pub fn finished(self, was_running: bool, course: &Course) -> Result<bool> {
        let now = course.attempt();
        let (track, stage) = now.leg();
        check(
            track == 0
                && now.kinds()[0] == Kind::Clean
                && (self == Self::MAIN || now.kinds()[1] == Kind::Clean)
                && if self == Self::MAIN {
                    !now.single()
                } else {
                    now.single() && stage == self.start()
                },
            "left selected route",
        )?;
        if now.handed_over() || now.over() {
            let intermediate = self != Self::MAIN && course.restart_target(0, stage + 1).is_some();
            check(
                was_running && now.handed_over() == intermediate,
                "wrong finish boundary",
            )?;
            return Ok(true);
        }
        check(
            now.running() || (!was_running && course.waiting()),
            "attempt restarted",
        )?;
        Ok(false)
    }

    /// The clean time that this tick gave the route, by the course's own clock,
    /// whatever came before: a stage alone, or on the way through the main run.
    pub fn time(self, before: &Attempt, course: &Course) -> Option<f64> {
        let now = course.attempt();
        let (track, stage) = now.leg();
        if track != 0 || !before.running() {
            return None;
        }
        let clean = now.kinds() == [Kind::Clean; 2];
        if self == Self::MAIN {
            return now.clock().filter(|_| now.over() && !now.single() && clean);
        }
        let n = self.start();
        // Only the last stage ends at the end of the course.
        if now.over() != course.restart_target(0, n + 1).is_none() {
            return None;
        }
        if now.single() {
            let done = now.over() || now.handed_over();
            return now.clock().filter(|_| done && stage == n && clean);
        }
        let (done, time) = now.stage_done(before)?;
        (done == n && before.kinds()[1] == Kind::Clean).then_some(time)
    }
}

impl std::fmt::Display for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if *self == Self::MAIN {
            f.write_str("main")
        } else {
            write!(f, "stage {}", self.0)
        }
    }
}

/// The elapsed claim is only a cross-check. It never drives the course clock.
pub struct Tape {
    pub map: &'static Map,
    pub route: Route,
    /// None: one go from the route's own start to its first finish. Else the
    /// restart this line of input begins at. Between that and the finish may be
    /// other stages, falls and restarts, as the course has them.
    pub from: Option<Route>,
    pub inputs: Vec<Input>,
    pub elapsed_ticks: u32,
}

impl Tape {
    pub(crate) fn header(&self) -> Header {
        Header {
            map: self.map,
            route: self.route,
            from: self.from,
            count: self.inputs.len(),
            elapsed_ticks: self.elapsed_ticks,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.encode_with_limit(MAX_TICKS)
    }

    pub fn encode_with_limit(&self, max_ticks: usize) -> Result<Vec<u8>> {
        let header = self.header();
        header.validate(max_ticks)?;
        let n = self.inputs.len();
        let mut bytes = Vec::with_capacity(HEADER + n * FRAME + CHECKSUM);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(CONTRACT.as_bytes());
        bytes.extend_from_slice(&(n as u32).to_le_bytes());
        bytes.extend_from_slice(&self.elapsed_ticks.to_le_bytes());
        let map = MAPS.iter().position(|m| m == self.map);
        let map = map.ok_or("unknown map")? as u32;
        let from = match self.from {
            None => 0,
            Some(Route::MAIN) => FROM_MAIN,
            Some(r) => r.0,
        };
        let leg = map << 16 | from << 8 | self.route.0;
        bytes.extend_from_slice(&leg.to_le_bytes());
        for input in &self.inputs {
            input.within(&header)?;
            for value in input.axes.into_iter().chain([input.pitch, input.yaw]) {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.extend_from_slice(&[input.buttons, 0, 0, 0]);
        }
        bytes.extend_from_slice(&digest(&bytes));
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        check(
            (HEADER + CHECKSUM..=MAX_BYTES).contains(&bytes.len()),
            "invalid recording length",
        )?;
        let header = Header::parse(bytes[..HEADER].try_into()?, MAX_TICKS)?;
        let Header {
            map,
            count,
            elapsed_ticks,
            route,
            from,
        } = header;
        let (body, checksum) = bytes.split_at(bytes.len() - CHECKSUM);
        check(body.len() == HEADER + count * FRAME, "wrong command count")?;
        // Detect corruption, not authorship. Still validate every command and
        // derive the result independently even if the checksum is correct.
        check(digest(body) == checksum, "damaged recording")?;
        let mut inputs = Vec::with_capacity(count);
        for (tick, frame) in body[HEADER..].as_chunks::<FRAME>().0.iter().enumerate() {
            inputs.push(Input::decode(frame, &header).map_err(|e| format!("tick {tick}: {e}"))?);
        }
        Ok(Self {
            map,
            route,
            from,
            inputs,
            elapsed_ticks,
        })
    }
}

/// Backed by a private, immutable file. Validate the entire envelope and all
/// frames before opening a native world. Replay checks each frame again.
pub struct Recording<R> {
    pub(crate) header: Header,
    input: std::io::BufReader<R>,
}

impl<R: std::io::Read + std::io::Seek> Recording<R> {
    pub fn open(mut file: R, max_ticks: usize) -> Result<Self> {
        use std::io::{Seek, SeekFrom};
        let max = byte_limit(max_ticks)?;
        let len = file.seek(SeekFrom::End(0))?;
        check(
            ((HEADER + CHECKSUM) as u64..=max as u64).contains(&len),
            "invalid recording length",
        )?;
        file.rewind()?;
        let mut raw = [0; HEADER];
        file.read_exact(&mut raw)?;
        let header = Header::parse(&raw, max_ticks)?;
        let body = HEADER + header.count * FRAME;
        check(len == (body + CHECKSUM) as u64, "wrong command count")?;
        file.rewind()?;
        let sum = crate::sha256::read_exact(&mut file, body)?;
        let mut checksum = [0; CHECKSUM];
        file.read_exact(&mut checksum)?;
        check(sum == checksum, "damaged recording")?;
        let mut tape = Self {
            header,
            input: std::io::BufReader::new(file),
        };
        tape.input.seek(SeekFrom::Start(HEADER as u64))?;
        for command in tape.commands() {
            command?;
        }
        tape.input.seek(SeekFrom::Start(HEADER as u64))?;
        Ok(tape)
    }

    pub fn map(&self) -> &'static Map {
        self.header.map
    }

    pub(crate) fn commands(&mut self) -> impl Iterator<Item = Result<Input>> + '_ {
        use std::io::Read;
        (0..self.header.count).map(|_| {
            let mut buf = [0; FRAME];
            self.input.read_exact(&mut buf)?;
            Input::decode(&buf, &self.header)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let c = Cmd {
            forward: -26.375,
            side: 450.,
            jump: 1,
            walk: 1,
            ..Default::default()
        };
        Tape {
            map: &MAPS[0],
            route: Route::MAIN,
            from: None,
            inputs: vec![Input::capture([-89., -0.], &c).unwrap(); 3],
            elapsed_ticks: 1,
        }
        .encode()
        .unwrap()
    }

    #[test]
    fn streaming_limits_and_validation() -> Result<()> {
        use std::io::Cursor;
        let mut t = Tape::decode(&sample())?;
        t.inputs.resize(MAX_TICKS + 1, t.inputs[0]);
        assert!(t.encode().is_err());
        let mut bytes = t.encode_with_limit(MAX_TICKS + 1)?;
        assert!(Tape::decode(&bytes).is_err());
        assert!(Recording::open(Cursor::new(&bytes), MAX_TICKS).is_err());
        assert!(byte_limit(usize::MAX).is_err());
        assert!(t.encode_with_limit(LONGEST_TICKS + 1).is_err());
        let mut stream = Recording::open(Cursor::new(&bytes), LONGEST_TICKS)?;
        assert!(stream.commands().map(|v| v.unwrap()).eq(t.inputs));
        for n in [0, HEADER - 1, HEADER, bytes.len() - 1] {
            assert!(Recording::open(Cursor::new(&bytes[..n]), LONGEST_TICKS).is_err());
        }
        bytes.push(0);
        assert!(Recording::open(Cursor::new(&bytes), LONGEST_TICKS).is_err());
        bytes.pop();
        bytes[HEADER] ^= 1;
        assert!(Recording::open(Cursor::new(&bytes), LONGEST_TICKS).is_err());
        Ok(())
    }

    #[test]
    fn exact_round_trip_leaves_rules_to_the_simulator() {
        let bytes = sample();
        let tape = Tape::decode(&bytes).unwrap();
        assert_eq!(bytes, tape.encode().unwrap());
        let mut p = Player::default();
        let mut cmd = Cmd::native_defaults();
        tape.inputs[0].apply(&mut p, &mut cmd);
        assert_eq!(p.yaw.to_bits(), (-0_f32).to_bits());
        assert_eq!((p.pitch, cmd.forward, cmd.side), (-89., -26.375, 450.));
        assert_eq!((cmd.jump, cmd.duck, cmd.walk), (1, 0, 1));
        assert_eq!((cmd.dt, cmd.gravity, cmd.version), (0.015, 800., 24));
    }

    #[test]
    fn configurable_planar_speeds_but_not_analog_vertical_or_zero_time() {
        let mut cmd = Cmd {
            forward: 800.5,
            side: -32_000.,
            up: -450.,
            ..Default::default()
        };
        let input = Input::capture([0.; 2], &cmd).unwrap();
        cmd.up = 0.25;
        assert!(Input::capture([0.; 2], &cmd).is_err());
        let tape = Tape {
            map: &MAPS[0],
            route: Route::MAIN,
            from: None,
            inputs: vec![input; 4],
            elapsed_ticks: 0,
        };
        assert!(tape.encode().is_err());
    }

    #[test]
    fn natural_retry_is_a_new_attempt_even_if_it_is_clean() {
        use crate::course::display_tests::{fixture, step};
        let mut course = fixture();
        course.reset();
        step(&mut course, 0., 100.);
        assert!(course.attempt().running());
        assert!(Route::MAIN.finished(false, &course).is_ok());
        step(&mut course, 100., 0.);
        assert!(course.waiting());
        assert_eq!(
            Route::MAIN.finished(true, &course).unwrap_err().to_string(),
            "attempt restarted"
        );
    }

    #[test]
    fn stages_only_accept_their_own_terminal_and_count_the_finish_tick() {
        use crate::course::display_tests::{fixture, step};
        for n in 1..=3 {
            let route = Route::stage(n).unwrap();
            let mut tape = Tape::decode(&sample()).unwrap();
            tape.route = route;
            assert_eq!(Tape::decode(&tape.encode().unwrap()).unwrap().route, route);
            let mut course = fixture();
            assert!(course.arm(0, n as usize));
            let x = 200. * (n - 1) as f32;
            assert!(route.at_start(&course));
            assert!(!Route::MAIN.at_start(&course));
            step(&mut course, x, x);
            assert!(!route.finished(false, &course).unwrap());
            step(&mut course, x, x + 100.);
            assert_eq!(course.attempt().clock(), Some(0.));
            step(&mut course, x + 100., x + 200.);
            assert!(route.finished(true, &course).unwrap());
            assert_eq!(course.attempt().clock(), Some(f64::from(0.015f32)));
            assert_eq!(course.attempt().handed_over(), n < 3);
            assert!(Route::MAIN.finished(true, &course).is_err());
            assert!(
                Route::stage(n % 3 + 1)
                    .unwrap()
                    .finished(true, &course)
                    .is_err()
            );
        }
        // Practice permits an END contact from stage one. It is not the
        // approved stage-one finish, even though the practice clock stopped.
        let mut c = fixture();
        assert!(c.arm(0, 1));
        step(&mut c, 0., 100.);
        step(&mut c, 100., 600.);
        assert!(c.attempt().over());
        assert!(Route::stage(1).unwrap().finished(true, &c).is_err());
    }

    #[test]
    fn no_short_trailing_or_damaged_data() {
        let mut bytes = sample();
        for i in 0..bytes.len() {
            assert!(Tape::decode(&bytes[..i]).is_err());
        }
        bytes[HEADER] ^= 1;
        assert!(Tape::decode(&bytes).is_err());
        bytes[HEADER] ^= 1;
        bytes.push(0);
        assert!(Tape::decode(&bytes).is_err());
    }

    #[test]
    fn the_map_stands_beside_the_route_and_old_recordings_stay_as_they_are() {
        let sealed = |leg: u32| {
            let mut bytes = sample();
            let body = bytes.len() - CHECKSUM;
            bytes[32..HEADER].copy_from_slice(&leg.to_le_bytes());
            let sum = digest(&bytes[..body]);
            bytes[body..].copy_from_slice(&sum);
            bytes
        };
        // Before there were other maps, the word was the route alone.
        for leg in 0..=3 {
            let tape = Tape::decode(&sealed(leg)).unwrap();
            assert_eq!((tape.map.name, tape.route.0), (MAP, leg));
            assert_eq!(tape.encode().unwrap(), sealed(leg));
        }
        for (i, map) in MAPS.iter().enumerate() {
            assert_eq!(Map::named(map.name), Some(map));
            let last = if map.stages > 1 { map.stages } else { 0 };
            for route in 0..=20 {
                let bytes = sealed((i as u32) << 16 | route);
                let Ok(tape) = Tape::decode(&bytes) else {
                    assert!(route > last, "{} {route}", map.name);
                    let stream = Recording::open(std::io::Cursor::new(&bytes), MAX_TICKS);
                    assert!(stream.is_err());
                    continue;
                };
                assert!(route <= last, "{} {route}", map.name);
                assert_eq!((tape.map, tape.route.0), (map, route));
                assert_eq!(tape.encode().unwrap(), bytes);
            }
        }
        assert!(Tape::decode(&sealed((MAPS.len() as u32) << 16)).is_err());
        assert!(Tape::decode(&sealed(u32::MAX)).is_err());
    }

    #[test]
    fn a_longer_line_says_where_it_begins_and_may_restart() {
        let stage = |n| Route::stage(n).unwrap();
        let mut tape = Tape::decode(&sample()).unwrap();
        for route in [Route::MAIN, stage(1), stage(3)] {
            for (from, byte) in [(Route::MAIN, 0xff), (stage(1), 1), (stage(3), 3)] {
                (tape.route, tape.from) = (route, Some(from));
                let bytes = tape.encode().unwrap();
                assert_eq!(bytes[32..36], [route.0 as u8, byte, 0, 0]);
                let back = Tape::decode(&bytes).unwrap();
                assert_eq!((back.route, back.from), (route, Some(from)));
                assert_eq!(back.encode().unwrap(), bytes);
            }
        }
        tape.from = Some(stage(4));
        assert!(tape.encode().is_err(), "no such stage on this map");
        tape.from = Some(stage(2));
        tape.map = &MAPS[1];
        assert!(tape.encode().is_err(), "a map in one piece");
        tape.map = &MAPS[0];

        // The restart key exists only there, in both readers.
        tape.inputs[1] = tape.inputs[1].after_restart();
        let mut bytes = tape.encode().unwrap();
        let back = Tape::decode(&bytes).unwrap();
        let keys = back.inputs.iter().map(|i| i.restarts());
        assert!(keys.eq([false, true, false]));
        let (mut p, mut c) = (Player::default(), Cmd::default());
        back.inputs[1].apply(&mut p, &mut c);
        assert_eq!((c.jump, c.duck, c.walk), (1, 0, 1));
        tape.from = None;
        assert!(tape.encode().is_err());
        bytes[33] = 0;
        let body = bytes.len() - CHECKSUM;
        let sum = digest(&bytes[..body]);
        bytes[body..].copy_from_slice(&sum);
        assert!(Tape::decode(&bytes).is_err());
        let stream = Recording::open(std::io::Cursor::new(&bytes), MAX_TICKS);
        assert!(stream.is_err());
    }

    #[test]
    fn a_stage_has_the_same_time_alone_after_another_and_on_the_way() {
        use crate::course::display_tests::{fixture, step};
        // Which route a step ended, and its time in ticks.
        let fly = |course: &mut Course, a, b| {
            let was = course.attempt();
            step(course, a, b);
            let routes = (0..=3).map(Route);
            let done = routes.filter_map(|r| Some((r.0, r.time(&was, course)?)));
            let ticks = |t: f64| (t / f64::from(0.015f32)).round() as u32;
            done.map(|(r, t)| (r, ticks(t))).collect::<Vec<_>>()
        };
        let mut c = fixture();
        assert!(c.arm(0, 1));
        assert_eq!(fly(&mut c, 0., 0.), []);
        assert_eq!(fly(&mut c, 0., 100.), []);
        assert_eq!(fly(&mut c, 100., 200.), [(1, 1)]);
        assert_eq!(fly(&mut c, 200., 200.), [], "waits in the next start");
        // On to the next, back into its start, and off again.
        assert_eq!(fly(&mut c, 200., 300.), []);
        assert_eq!(fly(&mut c, 300., 200.), []);
        assert_eq!(fly(&mut c, 200., 300.), []);
        assert_eq!(fly(&mut c, 300., 350.), []);
        assert_eq!(fly(&mut c, 350., 400.), [(2, 2)]);
        assert_eq!(fly(&mut c, 400., 500.), []);
        assert_eq!(fly(&mut c, 500., 600.), [(3, 1)], "the end, not of main");

        c.reset();
        assert_eq!(fly(&mut c, 0., 0.), []);
        assert_eq!(fly(&mut c, 0., 100.), []);
        assert_eq!(fly(&mut c, 100., 200.), [(1, 1)]);
        assert_eq!(fly(&mut c, 200., 200.), []);
        assert_eq!(fly(&mut c, 200., 300.), []);
        assert_eq!(fly(&mut c, 300., 400.), [(2, 1)]);
        assert_eq!(fly(&mut c, 400., 500.), []);
        assert_eq!(fly(&mut c, 500., 600.), [(0, 6), (3, 1)]);
        // Past a start into the end: that stage was not done.
        assert!(c.arm(0, 1));
        assert_eq!(fly(&mut c, 0., 100.), []);
        assert_eq!(fly(&mut c, 100., 600.), []);
        c.reset();
        assert_eq!(fly(&mut c, 0., 0.), []);
        assert_eq!(fly(&mut c, 0., 100.), []);
        assert_eq!(fly(&mut c, 100., 200.), [(1, 1)]);
        assert_eq!(fly(&mut c, 200., 300.), []);
        assert_eq!(fly(&mut c, 300., 600.), [(0, 3)]);
    }

    #[test]
    fn the_movement_knows_every_map_of_the_list() {
        let pins = include_str!("../motion/adapter.c");
        let pins = pins.split("} pins[] = {").nth(1).unwrap();
        let pins = pins.split("};").next().unwrap();
        assert_eq!(pins.matches(", \"").count(), MAPS.len());
        assert!(MAPS.iter().all(|m| pins.contains(m.hash)));
    }

    #[test]
    fn valid_checksum_does_not_authorize_invalid_commands() {
        for (offset, value) in [
            (0, 0),
            (8, 0),
            (24, u32::MAX),
            (28, 0),
            (28, 3),
            (32, 4),
            (32, u32::MAX),
            (HEADER, 32_001f32.to_bits()),
            (HEADER, f32::NAN.to_bits()),
            (HEADER + 4, f32::NEG_INFINITY.to_bits()),
            (HEADER + 8, 451f32.to_bits()),
            (HEADER + 12, 90f32.to_bits()),
            (HEADER + 16, 361f32.to_bits()),
            (HEADER + 20, 8),
            (HEADER + 20, 256),
            (HEADER + 20 + FRAME * 2, u32::MAX),
        ] {
            let mut b = sample();
            b[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            let (body, checksum) = b.split_at_mut(HEADER + 3 * FRAME);
            checksum.copy_from_slice(&digest(body));
            assert!(Tape::decode(&b).is_err(), "at {offset}");
            assert!(Recording::open(std::io::Cursor::new(b), MAX_TICKS).is_err());
        }
    }
}
