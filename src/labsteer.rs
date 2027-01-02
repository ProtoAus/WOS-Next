// SPDX-License-Identifier: GPL-2.0-or-later
//! Translate the solver's desired horizontal force to real travel-facing
//! commands. Only used when proposing inputs, never when replaying a tape.
use crate::{
    Result,
    commands::Input,
    simulation::{Cmd, Player},
};

fn delta(degrees: f32) -> f32 {
    (degrees + 180.).rem_euclid(360.) - 180.
}

/// The mover truncates signed view angles to 16-bit turns. Rotate by exact
/// quarter turns *after* truncation; truncating wish ± 90 instead changes a
/// bit when crossing zero and can knock the rider off the next ramp.
fn rotate(wish: f32, quarters: i32) -> f32 {
    let encoded = ((wish as f64 % 360.) * (65536. / 360.)) as i32;
    let view = (encoded - quarters * 16384) as i16;
    f32::from(view) * (360. / 65536.)
}

pub fn drive(p: Player, wish: f32, mut cmd: Cmd) -> Result<Input> {
    debug_assert!(cmd.side == 0. && cmd.forward >= 0.);
    if !wish.is_finite() || p.speed() < 20. {
        return Input::capture([0., wish], &cmd);
    }
    let heading = p.vel[1].atan2(p.vel[0]).to_degrees();
    if cmd.forward == 0. {
        return Input::capture([0., heading], &cmd);
    }
    let quarter = (delta(wish - heading) / 90.).round() as i32;
    let view = match quarter {
        -1 | 1 => {
            // Source right is (sin(yaw), -cos(yaw)). A leftward wish
            // therefore needs a negative side value, not a positive one.
            cmd.side = -(quarter as f32) * cmd.forward;
            cmd.forward = 0.;
            rotate(wish, quarter)
        }
        -2 | 2 => {
            cmd.forward = -cmd.forward;
            rotate(wish, quarter)
        }
        _ => wish,
    };
    Input::capture([0., view], &cmd)
}

/// One tick of steering that still means the same after the line before it has
/// changed: a direction to push, seen from the direction of travel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wish {
    /// Degrees from the heading, or from north-east zero when `still`.
    pub turn: f32,
    pub push: f32,
    pub jump: bool,
    /// On the ground or barely moving, where a heading says nothing.
    pub still: bool,
}
impl Wish {
    pub fn turn(turn: f32) -> Self {
        Self {
            turn,
            push: 450.,
            ..Default::default()
        }
    }
    /// What a recorded command asked of a player in this state.
    pub fn read(input: Input, before: &Player) -> Self {
        let (mut p, mut cmd) = (*before, Cmd::default());
        input.apply(&mut p, &mut cmd);
        let wish = p.yaw + (-cmd.side).atan2(cmd.forward).to_degrees();
        let still = before.grounded != 0 || before.speed() < 20.;
        let heading = before.vel[1].atan2(before.vel[0]).to_degrees();
        Self {
            turn: delta(if still { wish } else { wish - heading }),
            push: cmd.forward.hypot(cmd.side).min(450.),
            jump: cmd.jump != 0,
            still,
        }
    }
    pub fn input(self, p: Player) -> Result<Input> {
        let heading = p.vel[1].atan2(p.vel[0]).to_degrees();
        let wish = self.turn + if self.still { 0. } else { heading };
        let cmd = Cmd {
            forward: self.push,
            jump: i32::from(self.jump),
            ..Default::default()
        };
        drive(p, delta(wish), cmd)
    }
    /// Jump again on landing, straight on. Ground friction takes a fifth of a
    /// surfer's speed in four ticks, a jump takes nothing.
    pub fn hop() -> Self {
        Self {
            push: 450.,
            jump: true,
            ..Default::default()
        }
    }
    /// Faster than anyone runs, so this player arrived by air.
    pub fn hops(p: &Player) -> bool {
        p.grounded != 0 && p.speed() > 330.
    }
    /// Strafe towards a point. Aligned, it strafes from side to side.
    pub fn towards(p: Player, at: crate::V) -> Self {
        Self::along(p, std::array::from_fn(|i| at[i] - p.pos[i]))
    }
    /// Strafe until travelling in this direction.
    pub fn along(p: Player, to: crate::V) -> Self {
        let heading = p.vel[1].atan2(p.vel[0]).to_degrees();
        let side = delta(to[1].atan2(to[0]).to_degrees() - heading);
        Self::turn(90f32.copysign(side))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_recorded_command_reads_back_as_the_same_wish() {
        for heading in [-170f32, -45., 12., 91.] {
            let (s, c) = heading.to_radians().sin_cos();
            let p = Player {
                vel: [c * 700., s * 700., -50.],
                ..Default::default()
            };
            for turn in [-96f32, -90., 90., 92.] {
                let back = Wish::read(Wish::turn(turn).input(p).unwrap(), &p);
                assert!((back.turn - turn).abs() < 0.05, "{turn} {}", back.turn);
                assert_eq!((back.push, back.still), (450., false));
            }
        }
    }
    #[test]
    fn a_surfer_who_lands_jumps_on_without_turning() {
        let mut p = Player {
            vel: [0., 900., 0.],
            grounded: 1,
            ..Default::default()
        };
        assert!(Wish::hops(&p));
        let mut cmd = Cmd::default();
        Wish::hop().input(p).unwrap().apply(&mut p, &mut cmd);
        assert_eq!((cmd.jump, cmd.forward, cmd.side), (1, 450., 0.));
        assert!((p.yaw - 90.).abs() < 0.01);
        // Walking, or still in the air, is not a landing.
        p.vel = [0., 250., 0.];
        assert!(!Wish::hops(&p));
        (p.vel, p.grounded) = ([0., 900., 0.], 0);
        assert!(!Wish::hops(&p));
    }
    fn wire(yaw: f32) -> i16 {
        ((yaw as f64 % 360.) * (65536. / 360.)) as i32 as i16
    }
    #[test]
    fn lateral_wishes_use_side_keys_and_keep_exact_wire_direction() {
        for heading in [
            -179.99f32, -90.012, -22.45, 0., 2.71, 89.999, 110.212, 179.8,
        ] {
            let (s, c) = heading.to_radians().sin_cos();
            let mut p = Player {
                vel: [c * 850., s * 850., -80.],
                boarding: 1,
                ..Default::default()
            };
            for deg in [-96., 90., -90., 92., -87., 90.] {
                let wish = delta(heading + deg);
                let mut cmd = Cmd {
                    forward: 450.,
                    jump: 1,
                    ..Default::default()
                };
                drive(p, wish, cmd).unwrap().apply(&mut p, &mut cmd);
                assert_eq!(cmd.forward, 0.);
                assert_eq!(cmd.side, -450. * deg.signum());
                assert_eq!(cmd.jump, 1);
                assert!(delta(p.yaw - heading).abs() < 6.01);
                assert_eq!(
                    wire(p.yaw).wrapping_add(if cmd.side < 0. { 16384 } else { -16384 }),
                    wire(wish)
                );
            }
        }
    }
}
