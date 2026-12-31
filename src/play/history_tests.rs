// SPDX-License-Identifier: GPL-2.0-or-later
// cargo test --offline --locked -j1 -- --ignored --test-threads=1 practice_
use super::{Console, Game, Kind, MAP, MOVER};

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn prestrafe_waits_for_real_takeoff_and_keeps_the_launch_command() {
    use crate::{maps, video::Event};
    let _guard = MOVER.lock().unwrap();
    for native in [true, false] {
        let mut g = if native {
            Game::new(MAP, None).unwrap()
        } else {
            let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
            let world = super::surf::Surf::read(&maps::open("surf_anubis").unwrap()).unwrap();
            g.begin_surf(Box::new(world));
            g
        };
        let mut c = Console::new("surf_anubis", false);
        let settle = |g: &mut Game, c: &mut Console| {
            for _ in 0..128 {
                g.tick(c);
                if g.player.grounded != 0 {
                    return;
                }
            }
            panic!("spawn never landed");
        };
        settle(&mut g, &mut c);
        let floor = g.player;
        if native {
            g.enable_history().unwrap();
            g.saves.live();
            g.save_command("savepos", "1", false).unwrap();
        }
        c.run("bind x \"+forward;+moveright\"");
        g.player.pos[2] += 32.;
        g.player.grounded = 0;
        c.event(&Event::sample(0, 2, "S"));
        c.event(&Event::sample(0, 2, "X"));
        c.event(&Event::sample(0, 2, "W"));
        c.wheel = true;
        g.tick(&mut c);
        assert!(c.down("+forward"), "airborne scroll consumed the start");
        g.player = floor;
        c.wheel = true;
        g.tick(&mut c);
        assert!(g.player.vel[2] > 200. && !c.down("+forward"));
        assert_eq!((g.cmd.forward, g.cmd.side), (450., 450.));
        g.tick(&mut c);
        assert_eq!((g.cmd.forward, g.cmd.side), (-450., 450.));
        c.event(&Event::sample(0, 3, "S"));
        let mut repeat = Event::sample(0, 2, "W");
        repeat.clicks = 1;
        c.event(&repeat);
        g.tick(&mut c);
        assert_eq!((g.cmd.forward, g.cmd.side), (0., 450.));
        c.event(&Event::sample(0, 3, "X"));
        c.event(&Event::sample(0, 2, "X"));
        g.tick(&mut c);
        assert_eq!(g.cmd.forward, 450.); // fresh press works in air
        g.player = floor;
        c.wheel = true;
        g.tick(&mut c);
        assert!(g.player.vel[2] > 200. && c.down("+forward"));
        if native {
            g.save_command("loadpos", "1", false).unwrap();
            c.wheel = true;
            g.tick(&mut c);
            assert!(!c.down("+forward"));
        }
        g.restart();
        c.event(&Event::sample(0, 3, "X"));
        settle(&mut g, &mut c);
        c.run("+jump");
        g.tick(&mut c); // consume first jump even without forward
        assert!(g.player.vel[2] > 200.);
        c.run("+forward");
        for _ in 0..3 {
            g.tick(&mut c);
        }
        g.player = floor;
        g.tick(&mut c);
        assert!(g.player.vel[2] > 200. && c.down("+forward"));
        c.run("-jump;-forward;run_prestrafe 0");
        g.restart();
        settle(&mut g, &mut c);
        c.run("+forward;+jump");
        g.tick(&mut c);
        assert!(g.player.vel[2] > 200. && c.down("+forward"));
    }
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn practice_rewind() {
    let _guard = MOVER.lock().unwrap();
    let mut game = Game::new(MAP, None).unwrap();
    game.enable_history().unwrap();
    game.saves.live();
    let mut console = Console::new("surf_anubis", false);
    let run = |g: &mut Game, c: &mut Console, command: &str| {
        c.run(command);
        g.actions(c);
    };
    let sample = |g: &Game| {
        (
            g.ticks,
            g.player.pos,
            g.player.vel,
            g.player.yaw,
            g.player.eye,
        )
    };
    run(&mut game, &mut console, "+forward;+left");
    let mut frames = Vec::new();
    for _ in 0..900 {
        frames.push(sample(&game));
        game.tick(&mut console);
    }
    assert_ne!(frames[700].3, frames[899].3);
    let before_rewind = game.hud_revision;
    run(&mut game, &mut console, "savepos;rewind 3");
    assert_ne!(game.hud_revision, before_rewind);
    assert_eq!(sample(&game), frames[700]);
    assert_eq!(game.prev.pos, game.player.pos);
    // Resimulate the original future before replacing it with a different one.
    for expected in &frames[701..750] {
        game.tick(&mut console);
        assert_eq!(sample(&game), *expected);
    }
    run(&mut game, &mut console, "rewind 0.735;-left;+right");
    assert_eq!(sample(&game), frames[700]);
    for _ in 0..49 {
        game.tick(&mut console);
    }
    assert_ne!(sample(&game), frames[749]);
    let branch = sample(&game);
    game.tick(&mut console);
    run(&mut game, &mut console, "rewind 0.015");
    assert_eq!(sample(&game), branch);
    run(&mut game, &mut console, "rewind 10");
    assert_eq!(sample(&game), frames[900 - 667]);
    run(&mut game, &mut console, "rewind 3");
    assert_eq!(sample(&game), frames[900 - 667]);
    run(&mut game, &mut console, "loadpos 1;rewind 3");
    assert_eq!(game.ticks, 900);
    let before_restore = game.hud_revision;
    run(&mut game, &mut console, "loadpos");
    assert_eq!(game.ticks, 900);
    assert_ne!(game.hud_revision, before_restore);
    run(&mut game, &mut console, "restart;+forward");
    for _ in 0..30 {
        game.tick(&mut console);
    }
    let before = sample(&game);
    run(&mut game, &mut console, "sv_cheats 0;rewind 0.3;loadpos 2");
    assert_eq!(sample(&game), before);
    run(&mut game, &mut console, "sv_cheats 1;rewind 0.3");
    assert_eq!(game.ticks, before.0 - 20);
}

#[test]
#[ignore = "requires the local pinned Anubis BSP and exclusive mover access"]
fn held_turn_does_not_slide_a_teleport_destination() {
    use crate::{input::Input, video::Event};
    let _guard = MOVER.lock().unwrap();
    let mut c = Console::new("surf_anubis", false);
    let mut g = Game::new(MAP, None).unwrap();
    let mut q = Input::new(0);
    c.run("bind q +left;cl_yawspeed 200;setpos -2455 320 -220;setang 0 12");
    g.actions(&mut c);
    let mut press = Some(Event::sample(1_000_000, 2, "Q"));
    q.poll(|| press.take());
    // Both overlapping volumes (*88, *89) target a zero-degree landing.
    // Only the following tick may interpolate the still-held key again.
    for (ms, yaw, shown) in [(20, 0., 0.), (35, 3., 1.)] {
        q.frame(ms * 1_000_000, &mut c, &mut g, false, |g, c| {
            g.tick(c);
            true
        });
        assert_eq!(g.player.teleports, 1);
        assert!((g.player.yaw - yaw).abs() < 0.0001);
        assert!((g.view(&c, g.render_alpha, 0.).yaw - shown).abs() < 0.0001);
    }
}

#[test]
#[ignore = "requires local reviewed maps; run as a serial test"]
fn practice_timer_restores_route_and_attempt() {
    use crate::{course::Course, maps, pack::Result};
    fn exercise() -> Result<()> {
        let level = "surf_garden";
        let files = maps::open(level)?;
        let mut g = Game::new("../WOS-Client/ftesurf/maps/surf_garden.bsp", None)?;
        g.points = maps::viewpoints(&files)?;
        g.course = Some(Course::load(level)?);
        g.enable_history()?;
        g.saves.live();
        let mut c = Console::new(level, true);
        g.place(0, 5, true)?;
        let pose = g.player.pos;
        // The start has a lip. This fixture tests the clock, not the
        // ability of a forward-only input to clear the lip. Move the player
        // just beyond the launch in the open air, then advance actual ticks.
        g.player.pos[0] += 400.;
        g.player.pos[2] += 100.;
        for _ in 0..5 {
            g.tick(&mut c);
        }
        let timed = g.course_label.clone();
        assert!(
            timed.contains("Stage 5 running") && !timed.ends_with("0:00.000"),
            "{timed}: {pose:?} -> {:?}, warps {}",
            g.player.pos,
            g.player.teleports
        );
        let at_save = (g.player.pos, g.player.vel);
        g.save_command("savepos", "", false)?;
        g.place(3, 1, true)?;
        assert!(g.course_label.contains("Bonus 3"));
        assert_eq!(g.course.as_ref().unwrap().attempt().kinds()[0], Kind::Clean);
        g.save_command("loadpos", "1", false)?;
        // The same moment and clock, but no longer in one go.
        let timed = timed.replace("running", "running segmented");
        assert_eq!(g.course_label, timed);
        assert_eq!((g.player.pos, g.player.vel), at_save);
        g.tick(&mut c);
        g.rewind("0.015")?;
        assert_eq!(g.course_label, timed);
        assert_eq!((g.player.pos, g.player.vel), at_save);
        g.restart();
        assert_eq!(g.player.pos, pose);
        assert!(g.course_label.contains("Stage 5 armed"));
        assert_eq!(g.course.as_ref().unwrap().attempt().kinds()[0], Kind::Clean);
        Ok(())
    }
    let _guard = MOVER.lock().unwrap();
    exercise().unwrap();
}
