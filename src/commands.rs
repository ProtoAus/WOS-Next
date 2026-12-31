// SPDX-License-Identifier: GPL-2.0-or-later
//! Offline route experiment, not a claim of online play. The format has
//! no supplied player state, timer seed, rules, file paths or placement events.
use crate::{
    Result, check,
    course::{Course, Kind},
    digest,
    simulation::{Cmd, Player},
};

pub const MAP: &str = "surf_anubis";
pub const BSP_HASH: &str = "421fe7f8c75dd7038b692aae5d3d5c51416bef626b88bb0f30d7329326d0a5fd";
// One map, four independently selectable routes. V1 did not name a route.
const MAGIC: &[u8; 8] = b"WOSCMD02";
const CONTRACT: &str = env!("COURSE_ID");
const HEADER: usize = 36;
const FRAME: usize = 24;
const CHECKSUM: usize = 32;
pub const MAX_TICKS: usize = 60_000;
pub const MAX_BYTES: usize = HEADER + FRAME * MAX_TICKS + CHECKSUM;

/// Post-device, pre-movement input. Preserve f32 bits, including fractional
/// stick positions. No angle quantization until the actual movement step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    axes: [f32; 3],
    pitch: f32,
    yaw: f32,
    buttons: u8,
}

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
        check(buttons < 8, "unknown buttons")?;
        Ok(Self {
            axes,
            pitch,
            yaw,
            buttons,
        })
    }

    pub fn apply(self, p: &mut Player, c: &mut Cmd) {
        [c.forward, c.side, c.up] = self.axes;
        p.pitch = self.pitch;
        p.yaw = self.yaw;
        c.jump = i32::from(self.buttons & 1);
        c.duck = i32::from(self.buttons >> 1 & 1);
        c.walk = i32::from(self.buttons >> 2);
    }

    fn decode(bytes: &[u8; FRAME]) -> Result<Self> {
        let words = bytes.as_chunks::<4>().0;
        let [x, y, z, pitch, yaw] = std::array::from_fn(|i| f32::from_le_bytes(words[i]));
        check(bytes[21..] == [0; 3], "reserved command bits")?;
        Self::new([x, y, z], pitch, yaw, bytes[20])
    }
}

/// Route is a selector into trusted course data, never a spawn or timer seed.
/// In particular a standalone first stage is not a short main run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route(u32);

impl Route {
    pub const MAIN: Self = Self(0);

    pub fn stage(n: u32) -> Result<Self> {
        check((1..=3).contains(&n), "expected Anubis stage 1, 2 or 3")?;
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
    pub route: Route,
    pub inputs: Vec<Input>,
    pub elapsed_ticks: u32,
}

impl Tape {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let n = self.inputs.len();
        check((1..=MAX_TICKS).contains(&n), "invalid command count")?;
        check(
            (1..n).contains(&(self.elapsed_ticks as usize)),
            "invalid clock",
        )?;
        let mut bytes = Vec::with_capacity(HEADER + n * FRAME + CHECKSUM);
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(CONTRACT.as_bytes());
        bytes.extend_from_slice(&(n as u32).to_le_bytes());
        bytes.extend_from_slice(&self.elapsed_ticks.to_le_bytes());
        bytes.extend_from_slice(&self.route.0.to_le_bytes());
        for input in &self.inputs {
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
        check(&bytes[..8] == MAGIC, "unknown recording format")?;
        check(
            &bytes[8..24] == CONTRACT.as_bytes(),
            "wrong simulation revision",
        )?;
        let count = u32::from_le_bytes(bytes[24..28].try_into()?) as usize;
        let elapsed_ticks = u32::from_le_bytes(bytes[28..32].try_into()?);
        let route = match u32::from_le_bytes(bytes[32..36].try_into()?) {
            0 => Route::MAIN,
            n => Route::stage(n)?,
        };
        let (body, checksum) = bytes.split_at(bytes.len() - CHECKSUM);
        check(
            (1..=MAX_TICKS).contains(&count) && body.len() == HEADER + count * FRAME,
            "wrong command count",
        )?;
        check(
            (1..count).contains(&(elapsed_ticks as usize)),
            "invalid clock",
        )?;
        // Detect corruption, not authorship. Still validate every command and
        // derive the result independently even if the checksum is correct.
        check(digest(body) == checksum, "damaged recording")?;
        let mut inputs = Vec::with_capacity(count);
        for (tick, frame) in body[HEADER..].as_chunks::<FRAME>().0.iter().enumerate() {
            inputs.push(Input::decode(frame).map_err(|e| format!("tick {tick}: {e}"))?);
        }
        Ok(Self {
            route,
            inputs,
            elapsed_ticks,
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
            route: Route::MAIN,
            inputs: vec![Input::capture([-89., -0.], &c).unwrap(); 3],
            elapsed_ticks: 1,
        }
        .encode()
        .unwrap()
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
            route: Route::MAIN,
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
        }
    }
}
