// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::video::{Event, GLYPHS};

pub(super) fn blank() -> Ui {
    let glyphs = (0..GLYPHS)
        .map(|i| Glyph {
            advance: 10.,
            w: 8.,
            h: 12.,
            u: (i % 96) as f32,
            ..Default::default()
        })
        .collect();
    Ui::new(glyphs)
}
fn preview() -> (Ui, Console, Game) {
    let mut c = Console::new("ticktest", false);
    c.run("hud_speed_show 1;hud_speed_x 0.5;sv_cheats 1");
    (blank(), c, Game::new("", Some(([0.; 3], [0.; 3]))).unwrap())
}
fn draw(ui: &mut Ui, c: &Console, g: &Game) -> (u64, u64) {
    ui.verts.clear();
    ui.tick_hud(c, g);
    assert!(!ui.verts.is_empty());
    ui.simulation
        .key
        .expect("tick HUD must populate a cache key")
}

#[test]
fn visible_meter_updates_on_ticks_not_on_render_or_console_typing() {
    for dt in [0.015, 0.010] {
        let (mut ui, mut c, mut g) = preview();
        let initial = draw(&mut ui, &c, &g);
        let before = ui.verts.clone();
        let mut cmd = g.cmd;
        cmd.dt = dt;
        cmd.forward = 450.;
        g.step(cmd);
        assert!(g.speed() > 0.);
        let moving = draw(&mut ui, &c, &g);
        assert_ne!(moving, initial);
        assert_ne!(ui.verts, before);
        let reference = ui.verts.clone();
        for _ in 0..10 {
            assert_eq!(draw(&mut ui, &c, &g), moving);
            assert_eq!(ui.verts, reference);
        }
        let old = g.player.yaw;
        c.dx = 12.;
        g.look(&mut c);
        assert_ne!(old, g.player.yaw);
        assert_eq!(draw(&mut ui, &c, &g), moving);
        c.toggle();
        c.event(&Event::sample(0, 4, "hud"));
        assert_eq!(c.input, "hud");
        assert_eq!(draw(&mut ui, &c, &g), moving);
        assert_eq!(ui.verts, reference);
        c.run("hud_speed_x 0.35");
        let shifted = draw(&mut ui, &c, &g);
        assert_ne!(moving, shifted);
        assert_ne!(ui.verts, reference);
        cmd.forward = 0.;
        g.step(cmd);
        assert_ne!(draw(&mut ui, &c, &g), shifted);
    }
}

#[test]
fn placement_and_repeated_tick_zero_are_not_cache_hits() {
    let (mut ui, mut c, mut g) = preview();
    let start = draw(&mut ui, &c, &g);
    c.run("setpos 10 20 30");
    g.actions(&mut c);
    assert_eq!(g.player.pos, [10., 20., 30.]);
    let placed = draw(&mut ui, &c, &g);
    assert_ne!(start, placed);
    g.restart();
    assert_eq!(g.player.pos, [0.; 3]);
    assert_ne!(draw(&mut ui, &c, &g), placed);
    // Preview's noclip command is a no-op. Exercise the real toggle branch
    // without invoking native movement or letting Drop touch global motion.
    let mut g = std::mem::ManuallyDrop::new(g);
    let camera = g.camera.take();
    let old = g.noclip;
    let before = draw(&mut ui, &c, &g);
    c.run("noclip");
    g.actions(&mut c);
    assert_ne!(g.noclip, old);
    assert_ne!(draw(&mut ui, &c, &g), before);
    g.camera = camera;
    drop(std::mem::ManuallyDrop::into_inner(g));
}

#[test]
fn board_labels_and_cost_units_refresh_even_between_ticks() {
    let (mut ui, mut c, mut g) = preview();
    c.run("hud_speed 0;hud_energy 0;hud_board_y 0.25");
    g.ticks = 10;
    g.board = Some(crate::play::Board {
        at: g.time(),
        grade: 1,
        kept: 98.72,
        cost: 22.5,
        loss: 13.6,
        ..Default::default()
    });
    // Decode the actual draw list via preview's synthetic glyph atlas.
    for (change, grade, cost) in [
        ("", "good  98.7%", "-23e"),
        ("hud_board_words 1", "good  98.7% kept", "board -23e"),
        ("hud_seq_units 0", "good  98.7% kept", "cost 14"),
        (
            "hud_seq_units 0.5;hud_board_words 2",
            "good  98.7% kept",
            "cost 14",
        ),
        ("hud_board_grade 0;hud_board_words 0", "98.7%", "14"),
        ("hud_seq_units 2;hud_board_kept 0", "", "-23e"),
        ("hud_board_grade 1;hud_board_cost 0", "good", ""),
    ] {
        c.run(change);
        draw(&mut ui, &c, &g);
        let line = |y| {
            ui.verts
                .iter()
                .filter(|v| v[1] == y)
                .map(|v| char::from(32 + (v[8] * crate::video::ATLAS_W as f32) as u8))
                .collect::<String>()
        };
        assert_eq!(line(346.), grade, "{change}");
        assert_eq!(line(370.), cost, "{change}");
    }
    c.run("hud_board_cost 1");
    g.board.as_mut().unwrap().cost = 0.4;
    g.step(g.cmd);
    draw(&mut ui, &c, &g);
    let sign = ui.verts.iter().find(|v| v[1] == 370.).unwrap();
    assert_eq!((sign[8] * crate::video::ATLAS_W as f32) as u8 + 32, b'+');
}

#[test]
fn boarding_grade_and_edges_fade_on_ticks_not_render_frames() {
    let (mut ui, mut c, mut g) = preview();
    c.run("hud_boarding 1; hud_boarding_fade 1; hud_board_fade 1; hud_speed 0; hud_energy 0");
    g.ticks = 100;
    g.board = Some(crate::play::Board {
        at: g.time() - 0.8,
        kept: 99.,
        ..Default::default()
    });
    g.leave = Some((g.time() - 0.7, 250., Some(22.), None));
    let scene = Scene::menu();
    let mut render = |g: &Game, t| {
        ui.draw(&c, g, &scene, 1000., t, true);
        let mut result = [0.; 3];
        for (i, y) in [
            c.num("hud_board_y") * 1200. + 46.,
            c.num("hud_boarding_y") * 1200.,
            c.num("hud_boarding_y") * 1200. + 24.,
        ]
        .into_iter()
        .enumerate()
        {
            result[i] = ui
                .verts
                .iter()
                .find(|q| q[12] == 0. && q[1] == y.round())
                .unwrap()[7];
        }
        result
    };
    let before = render(&g, 0.);
    assert!(before.iter().all(|a| *a > 0. && *a < 1.));
    for frame in 1..15 {
        g.render_alpha = frame as f32 / 15.;
        assert_eq!(render(&g, frame as f32 / 1000.), before);
    }
    g.step(g.cmd);
    let after = render(&g, 0.015);
    assert!(after.into_iter().zip(before).all(|(a, b)| a < b));
}

#[test]
fn hud_background_changes_only_fills_even_with_frozen_samples() {
    use crate::telemetry::{Mode, Telemetry};
    let (mut ui, mut c, g) = preview();
    let scene = Scene::menu();
    let mut stats = Telemetry::default();
    stats.configure(Mode {
        times: true,
        graph: 3,
        budget: 3,
        pipeline: 2,
    });
    c.run("cl_drawhud 0; cl_showfps 2");
    let mut original = None;
    for (cmd, expected) in [
        ("", 0.9),
        ("hud_bg_alpha 0.35", 0.35),
        ("hud_bg_alpha 0", 0.),
        ("hud_bg_alpha 1", 1.),
        ("hud_bg_alpha 2", 1.),
        ("hud_bg_alpha -0.1", 1.),
    ] {
        c.run(cmd);
        assert_eq!(c.num("hud_bg_alpha"), expected);
        ui.draw(&c, &g, &scene, 144., 0., true);
        ui.foreground(&c, &g, 0., &stats);
        let mut panels = 0;
        let mut grids = 0;
        let mut foreground = vec![];
        for q in &ui.verts {
            if q[12] == 1. && matches!(q[13], 7. | 8.) {
                assert_eq!(q[7], expected);
                panels += 1;
            } else if q[12] == 1. && q[13] == 2. && q[2] == 400. {
                assert_eq!(q[7], 0.53 * expected);
                grids += 1;
            } else {
                foreground.push(*q);
            }
        }
        assert_eq!(
            (panels, grids),
            if expected == 0. { (0, 0) } else { (5, 4) }
        );
        assert!(!foreground.is_empty());
        assert_eq!(
            original.get_or_insert_with(|| foreground.clone()),
            &foreground
        );
    }
}

#[test]
fn energy_preserves_unknown_and_negative_heights() {
    let (_, mut c, mut g) = preview();
    g.player.vel = [0.; 3];
    g.player.pos[2] = 100.;
    c.run("hud_energy 2; sv_gravity 800; hud_energy_ref 1");
    assert_eq!(g.energy(&c), None);
    g.jump_z = Some(200.);
    assert_eq!(g.energy(&c), Some(-400.));
    c.run("hud_energy 1; hud_energy_ref 0");
    assert_eq!(g.energy(&c), Some(-100.)); // no zone: use the takeoff
    assert_eq!(g.boarding_energy(&c, Some(22.), Some(84.)), Some(22.));
    g.reset_readouts(Some((0, 0)));
    g.jump_z = Some(200.);
    assert_eq!(g.boarding_energy(&c, Some(22.), Some(84.)), Some(-116.));
    assert_eq!(g.boarding_energy(&c, Some(22.), None), None);
}

#[test]
fn energy_responds_to_gravity_between_ticks_without_reformatting_on_mouse_input() {
    let (mut ui, mut c, mut g) = preview();
    g.jump_z = Some(0.);
    g.player.vel = [400., 0., 0.];
    c.run("hud_energy 1; sv_gravity 800");
    let before = draw(&mut ui, &c, &g);
    let old = ui.verts.clone();
    assert_eq!(g.energy(&c), Some(100.));
    c.run("sv_gravity 400");
    assert_eq!(g.energy(&c), Some(200.));
    let after = draw(&mut ui, &c, &g);
    assert_ne!(before, after);
    assert_ne!(old, ui.verts);
    c.run("sv_gravity 400; sensitivity 3");
    assert_eq!(draw(&mut ui, &c, &g), after);
}

#[test]
fn presentation_count_does_not_drive_simulation_or_local_ticks() {
    use crate::{
        input::Input,
        telemetry::{Mode, STEP, Telemetry},
    };
    for fps in [30u64, 144, 1000, 2000] {
        let (mut ui, mut c, mut g) = preview();
        let mut scheduler = Input::new(0);
        let mut t = Telemetry::default();
        t.configure(Mode {
            graph: 3,
            ..Default::default()
        });
        let mut changes = 0;
        let mut previous = draw(&mut ui, &c, &g);
        for i in 1..=fps {
            let frame = scheduler.frame(i * 1_000_000_000 / fps, &mut c, &mut g, false, |g, c| {
                g.tick(c);
                true
            });
            t.moved(&frame, STEP);
            let next = draw(&mut ui, &c, &g);
            assert_eq!(next != previous, frame.ticks != 0);
            previous = next;
            changes += u64::from(frame.ticks != 0);
            let moment = ui.verts.len();
            ui.foreground(&c, &g, 0., &t);
            assert!(ui.verts.len() > moment);
        }
        assert_eq!(changes, fps.min(66));
        assert_eq!(g.ticks, 66);
        assert_eq!(t.graph.revision, 1 + changes);
    }
}
