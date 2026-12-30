// SPDX-License-Identifier: GPL-2.0-or-later
//! Compare the two production map-query paths at the same start. The tested
//! floor is on an already verified native map. Never stage a local BSP here.
use super::{Game, MOVER, Spawn, surf::Surf};
use crate::{maps, pack::Result};

#[test]
#[ignore = "needs the pinned Anubis pack and exclusive movement access"]
fn same_ground_hold_jump_and_flight_on_both_backends() -> Result<()> {
    let _guard = MOVER.lock().unwrap();
    let (files, bsp) = maps::load_level("surf_anubis", true, true)?;
    let world = Surf::read(&files)?;
    let mut local = Game::spawn(Spawn::local(world.spawn));
    local.begin_surf(Box::new(world));
    let mut native = Game::spawn(Spawn::prepare(bsp, None)?);
    assert!(local.surf.is_some() && native.surf.is_none());
    assert!(local.camera.is_none() && native.camera.is_none());
    let idle = native.cmd;
    for _ in 0..240 {
        native.step(idle);
        if native.player.grounded != 0 {
            break;
        }
    }
    let floor = native.player;
    assert_ne!(floor.grounded, 0);
    assert_eq!(floor.ducked, 0);
    for action in ["hold", "jump", "flight", "walk"] {
        // Reset both hidden states; only seed the initial player pose, once.
        for g in [&mut native, &mut local] {
            g.restart();
            g.player = floor;
            g.prev = floor;
        }
        let mut jumps = 0;
        for t in 0..64 {
            let mut cmd = idle;
            match action {
                // Longer than 400 ms down and 200 ms back up at 15 ms/tick.
                "hold" => cmd.duck = i32::from(t < 36),
                "jump" => cmd.jump = i32::from(t == 0),
                "flight" => {
                    cmd.noclip = 1;
                    cmd.up = if t < 8 { 450. } else { 0. };
                }
                _ => cmd.forward = if t < 6 { 450. } else { 0. },
            }
            let jumped = native.step_observed(cmd, None, false);
            assert_eq!(
                jumped,
                local.step_observed(cmd, None, false),
                "{action} tick {t}"
            );
            jumps += usize::from(jumped);
            let a = native.player;
            let b = local.player;
            assert_eq!(
                (a.grounded, a.ducked),
                (b.grounded, b.ducked),
                "{action} tick {t}"
            );
            assert_eq!((a.teleports, b.teleports), (0, 0));
            for (left, right) in [(a.pos, b.pos), (a.vel, b.vel)] {
                for (x, y) in left.into_iter().zip(right) {
                    assert!((x - y).abs() < 0.001, "{action} tick {t}: {x} vs {y}");
                }
            }
            assert!((a.eye - b.eye).abs() < 0.001);
            if action == "hold" {
                assert_ne!(a.grounded, 0);
                if (32..36).contains(&t) {
                    assert_ne!(a.ducked, 0);
                    assert!(a.eye < floor.eye);
                }
                if t >= 56 {
                    assert_eq!(a.ducked, 0);
                    assert!((a.eye - floor.eye).abs() < 0.001);
                }
            }
            if t == 5 && action == "walk" {
                assert!(a.speed() > 1.);
            }
            if t == 5 && matches!(action, "jump" | "flight") {
                assert!(a.pos[2] > floor.pos[2] + 1.);
            }
        }
        assert_eq!(jumps, usize::from(action == "jump"));
    }
    Ok(())
}
