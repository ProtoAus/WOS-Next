// SPDX-License-Identifier: GPL-2.0-or-later
//! Surf Adviser measurements from per-command states. No guessing through teleports.
use wosnext::simulation::Player;

pub const SPAN: usize = 24;
#[derive(Debug, Clone, Copy)]
pub struct Ride {
    pub board: usize, // first contact
    pub off: usize,   // first non-contact
    pub air: Option<f32>,
    pub entry: f32,
    pub board_energy: f32,
    pub ride_energy: f32,
    pub reverse: f32,
    pub exit_h: f32,
    pub exit_z: f32,
    pub angle: Option<f32>,
}

pub fn reverse(samples: &[Player]) -> f32 {
    let (mut net, mut travel) = (0., 0.);
    for pair in samples.windows(2) {
        let turn = (pair[1].yaw - pair[0].yaw + 180.).rem_euclid(360.) - 180.;
        net += turn;
        travel += turn.abs();
    }
    (travel - net.abs()) * 0.5
}

fn air_gain(frames: &[Player], board: usize, zero: usize) -> Option<f32> {
    let entry = frames[board - 1];
    let mut launch = board - 1;
    while launch > zero {
        let p = frames[launch];
        if p.teleports != entry.teleports || p.grounded != 0 || p.boarding != 0 {
            break;
        }
        launch -= 1;
    }
    // Require an observed transition and at least 0.10s of subsequent flight.
    let p = frames[launch];
    (p.teleports == entry.teleports && (p.grounded != 0 || p.boarding != 0) && board - launch >= 9)
        .then(|| entry.speed() - frames[launch + 1].speed())
}

pub fn rides(frames: &[Player], zero: usize, g: f32) -> Vec<Ride> {
    let mut rides = Vec::new();
    let mut k = zero;
    while k < frames.len() {
        if frames[k].boarding == 0 {
            k += 1;
            continue;
        }
        let a = k;
        while k < frames.len() && frames[k].boarding != 0 {
            k += 1;
        }
        if a <= zero || k - a < 8 || k == frames.len() {
            continue;
        }
        let (before, first, out) = (frames[a - 1], frames[a], frames[k]);
        if before.teleports != out.teleports || before.grounded != 0 {
            continue;
        }
        let energy = |p: Player| p.mechanical_energy(g);
        let exit_h = out.speed();
        let exit_z = out.vel[2];
        rides.push(Ride {
            board: a,
            off: k,
            air: air_gain(frames, a, zero),
            entry: before.speed(),
            board_energy: energy(first) - energy(before),
            ride_energy: energy(out) - energy(first),
            reverse: reverse(&frames[a..=k]),
            exit_h,
            exit_z,
            angle: (exit_h > 0. || exit_z != 0.).then(|| exit_z.atan2(exit_h).to_degrees()),
        });
    }
    rides
}

pub fn show(rides: &[Ride], zero: usize) {
    fn measured(x: Option<f32>) -> String {
        x.map_or("--".into(), |n| format!("{n:+.1}"))
    }
    println!(
        "ride | ticks since departure | air gain | entry | board e | ride e | backturn | exit h | exit z | angle"
    );
    for (i, r) in rides.iter().enumerate() {
        println!(
            "{:>4} | {:>9}..{:<10} | {:>8} | {:>5.0} | {:>+7.1} | {:>+6.1} | {:>8.1} | {:>6.0} | {:>+6.0} | {:>6}",
            i + 1,
            r.board - zero,
            r.off - zero,
            measured(r.air),
            r.entry,
            r.board_energy,
            r.ride_energy,
            r.reverse,
            r.exit_h,
            r.exit_z,
            measured(r.angle)
        );
    }
    println!(
        "e = height-equivalent energy change, speed in u/s, angles in degrees, -- = unobserved."
    );
}

pub fn windows(rides: &[Ride], zero: usize, end: usize) -> Vec<usize> {
    let mut points = Vec::new();
    for r in rides {
        for stop in [r.board, r.board + 1, (r.board + r.off) / 2 + 1, r.off + 1] {
            // 24 changed inputs, with a running snapshot BEFORE the first, plus at least
            // 24 subsequent inputs for a second steering decision. stop is exclusive.
            if stop > zero + SPAN && stop + SPAN < end {
                points.push(stop);
            }
        }
    }
    points.sort_unstable();
    points.dedup();
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yaw_wrap_does_not_add_a_turn() {
        let frames = [179., -179., -176., -178.].map(|yaw| Player {
            yaw,
            ..Player::default()
        });
        assert_eq!(reverse(&frames), 2.);
    }
    #[test]
    fn board_and_ride_partition_energy() {
        let mut f = vec![Player::default(); 32];
        f[0].grounded = 1;
        f[1].vel[0] = 25.;
        f[11].vel[0] = 45.;
        for p in &mut f[12..20] {
            p.boarding = 1;
            p.pos[2] = 32.;
        }
        f[20].vel = [15., 0., -15.];
        let v = rides(&f, 0, 800.);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].air, Some(20.));
        assert_eq!(v[0].angle, Some(-45.));
        assert_eq!(
            v[0].board_energy + v[0].ride_energy,
            f[20].mechanical_energy(800.) - f[11].mechanical_energy(800.)
        );
        f[20].teleports += 1;
        assert!(rides(&f, 0, 800.).is_empty());
    }
    #[test]
    fn no_zero_or_partial_contacts() {
        let mut f = vec![Player::default(); 29];
        for p in &mut f[20..] {
            p.boarding = 1;
        }
        assert!(rides(&f, 0, 800.).is_empty());
        f[28].boarding = 0;
        let v = rides(&f, 0, 800.);
        assert_eq!(v[0].angle, None);
        assert_eq!(v[0].air, None);
        assert!(windows(&v, 0, 29).is_empty());
    }
}
