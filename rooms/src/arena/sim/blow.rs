// SPDX-License-Identifier: GPL-2.0-or-later
//! What a swung bat does to the body it meets. Whether it meets one is for
//! melee.rs; this is where, when and which way.
use super::*;

/// The barrel crosses the aim 180 ms after the press, and is a quarter turn
/// to either side 70 ms before and after (battle.rs sweeps balls with it).
const CROSS: f32 = 180.;
const HALF: f32 = 70.;
/// Nobody waits longer than this for the barrel to arrive.
const LONGEST: f32 = 90.;

pub(super) struct Hit {
    pub blow: Blow,
    /// Velocity of the body from then on.
    pub launch: V,
    /// Level, and to the side the barrel pulls them.
    pub way: V,
}

/// `age` ms into the swing of `a`. `b` is the target as the swinger saw them,
/// `vel` how fast they really go.
pub(super) fn bat(a: Rider, b: Rider, vel: V, weapon: Weapon, side: u8, age: u32) -> Hit {
    let away = flat(sub(b.pos, a.pos));
    let far = len(away);
    let front = look(a.yaw, 0.);
    let out = if far < 8. { front } else { unit(away) };
    let turn = if side == 2 { -1. } else { 1. };
    // The barrel travels to the left on a forehand.
    let along = mul([-out[1], out[0], 0.], turn);
    let bearing = (front[0] * out[1] - front[1] * out[0])
        .atan2(dot(front, out))
        .to_degrees();
    let (arc, power) = match weapon {
        Weapon::Bat => (75., 390.),
        Weapon::Stick => (75., 450.),
        Weapon::Lance => (62., 570.),
    };
    let edge = (14. / far.max(20.)).atan().to_degrees();
    let phase = ((bearing * turn - edge) / arc).clamp(-1., 1.);
    let wait = (CROSS + HALF * phase - age as f32).clamp(0., LONGEST);

    // Looking down takes the legs away, looking up the head.
    let pitch = a.pitch.clamp(-58., 58.);
    let rise = (11. - pitch).to_radians().tan() * (far - 10.).clamp(6., 150.);
    let high = (chest(a)[2] + rise - b.pos[2]).clamp(7., height(b) - 5.);
    let spot = add(add(mul(out, -10.), mul(along, -5.)), up(high));

    // Off the front of the barrel: on and away, and the way it swings.
    let way = unit(add(mul(out, 0.82), mul(along, 0.57)));
    let meeting = -dot(sub(vel, a.vel), way);
    let push = power + 1.5 * meeting.clamp(0., 1500.);
    let lift = (370. - 4. * pitch).clamp(210., 590.);
    let level = add(flat(vel), mul(way, push));
    Hit {
        blow: Blow {
            cause: match weapon {
                Weapon::Bat => Cause::Bat,
                Weapon::Stick => Cause::Stick,
                Weapon::Lance => Cause::Lance,
            },
            spot,
            wait: wait.round() as u8,
            ..Blow::default()
        },
        launch: cap(add(level, up(lift + 0.4 * vel[2])), 4000.),
        way,
    }
}

/// A bomb that goes off against a body, or in its hands.
pub(super) fn blast(r: Rider, at: V, incoming: V, hot: bool) -> Hit {
    let level = flat(incoming);
    let way = if len(level) < 1. {
        look(r.yaw + 180., 0.)
    } else {
        unit(level)
    };
    let speed = len(level);
    let high = (at[2] - r.pos[2]).clamp(7., height(r) - 5.);
    let launch = add(mul(flat(r.vel), 0.5), mul(way, 280. + 0.12 * speed));
    Hit {
        blow: Blow {
            cause: Cause::Bomb,
            hot,
            spot: add(mul(way, -12.), up(high)),
            ..Blow::default()
        },
        launch: cap(add(launch, up(430.)), 4000.),
        way,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stood(x: f32, y: f32) -> Rider {
        Rider {
            pos: [x, y, 0.],
            alive: true,
            ..Rider::default()
        }
    }
    #[test]
    fn a_body_goes_the_way_the_barrel_travels() {
        let (a, b) = (stood(0., 0.), stood(50., 0.));
        let fore = bat(a, b, [0.; 3], Weapon::Bat, 1, 100);
        let back = bat(a, b, [0.; 3], Weapon::Bat, 2, 100);
        assert!(fore.launch[0] > 250. && fore.launch[1] > 150. && fore.launch[2] > 250.);
        assert!((fore.launch[1] + back.launch[1]).abs() < 0.01);
        // Straight ahead the barrel needs some 65 ms more than the verdict.
        assert!((50..=80).contains(&fore.blow.wait), "{}", fore.blow.wait);
        assert_eq!(fore.blow.wait, back.blow.wait);
        assert_eq!(bat(a, b, [0.; 3], Weapon::Bat, 1, 200).blow.wait, 0);
        // It comes from the right: who stands there is hit first.
        let wait = |y| {
            bat(a, stood(40., y), [0.; 3], Weapon::Bat, 1, 100)
                .blow
                .wait
        };
        assert!(wait(-30.) < wait(0.) && wait(0.) < wait(30.));
    }
    #[test]
    fn aim_picks_the_spot_and_speed_adds_to_the_push() {
        let b = stood(50., 0.);
        let hit = |pitch: f32, mine: f32, theirs: f32| {
            let a = Rider {
                pitch,
                vel: [mine, 0., 0.],
                ..stood(0., 0.)
            };
            bat(a, b, [theirs, 0., 0.], Weapon::Bat, 1, 100)
        };
        let [low, mid, high] = [35., 0., -35.].map(|p| hit(p, 0., 0.));
        assert!(low.blow.spot[2] < 30. && mid.blow.spot[2] > 40.);
        assert!(high.blow.spot[2] >= mid.blow.spot[2] && high.launch[2] > low.launch[2]);
        // The near side of the body, for everybody.
        assert!(mid.blow.spot[0] < -5.);
        let still = mid.launch[0];
        assert!(hit(0., 800., 0.).launch[0] > still + 500.);
        // Running into it turns them back; running away keeps what they had.
        assert!(hit(0., 0., -700.).launch[0] > still);
        assert!((hit(0., 0., 700.).launch[0] - still - 700.).abs() < 0.1);
        let fast = hit(0., 3000., -3000.).launch;
        assert!(len(fast) <= 4000.1 && fast.into_iter().all(f32::is_finite));
        let inside = bat(b, b, [0.; 3], Weapon::Lance, 1, 100);
        assert!(inside.launch.into_iter().all(f32::is_finite) && inside.launch[0] > 300.);
    }
}
