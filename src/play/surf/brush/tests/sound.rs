// SPDX-License-Identifier: GPL-2.0-or-later
use super::super::sound::WORK;
use super::*;
use crate::material::Footing::*;

fn source(wide: bool) -> Files {
    let mut f = box_map(wide);
    f.insert("2".into(), vec![0; 64]);
    f.get_mut("2").unwrap()[32 + 12] = 1;
    f.insert("43".into(), b"metal_sign\0rock\0".to_vec());
    f.insert(
        "44".into(),
        [0u32, 11].into_iter().flat_map(u32::to_le_bytes).collect(),
    );
    f.insert("6".into(), vec![0; 144]);
    f.get_mut("6").unwrap()[68] = 1;
    f.insert(
        "materials/metal_sign.vmt".into(),
        br#"Patch { include "materials/base.vmt" replace { "$surfaceprop" "Wood_Panel" } }"#
            .to_vec(),
    );
    f.insert(
        "materials/base.vmt".into(),
        br#"LightmappedGeneric { "$surfaceprop" "plastic" "$surfaceprop2" "grass" }"#.to_vec(),
    );
    f.insert(
        "materials/rock.vmt".into(),
        br#"LightmappedGeneric { "$surfaceprop" "METALGRATE" }"#.to_vec(),
    );
    // top is the second texinfo, others are the first
    f.get_mut("19").unwrap()[if wide { 4 * 16 + 4 } else { 4 * 8 + 2 }] = 1;
    f
}

fn player(x: f32, z: f32) -> Player {
    Player {
        pos: [x, 0., z],
        ..Default::default()
    }
}

fn load(f: &Files) -> Hulls {
    let sounds = Footings::compile(f);
    let mut b = Builder::new(f, &sounds).unwrap();
    b.model(0, ZERO, None).unwrap();
    b.finish().unwrap()
}

impl Hulls {
    // Deliberately has no render geometry. Exercise the game -> mixer handoff.
    pub(crate) fn sound_fixture() -> Self {
        load(&source(false))
    }
}

#[test]
fn surface_per_side_after_patch_resolution_not_filename_or_render_faces() {
    for wide in [false, true] {
        let f = source(wide);
        let d = Footings::compile(&f);
        assert_eq!(
            (d.get(0, false), d.get(1, false), d.get(1, true)),
            (Grate, Panel, Grass)
        );
        let h = load(&f);
        drop(f);
        assert_eq!(h.planes.len(), h.sounds.len());
        assert_eq!(h.foot_sound(&player(0., 16.03125)), Panel);
        assert_eq!(h.foot_sound(&player(43., 16.)), Panel, "overhang");
        assert_eq!(h.foot_sound(&player(50., 16.)), Concrete, "no support");
        let mut a = player(53., 0.);
        a.vel = [-600., 0., 0.];
        assert_eq!(h.impact_sound(&a, &player(48.031, 0.), 0.015), Grate);
        let roof = Player {
            vel: [0., 0., 250.],
            ..player(0., -80.)
        };
        assert_eq!(h.impact_sound(&roof, &player(0., -78.), 0.015), Grate);
    }
}

#[test]
fn bad_or_absent_metadata_never_fails_a_load_and_silent_is_not_unknown() {
    for key in ["2", "6", "43", "44", "materials/base.vmt"] {
        let mut f = source(false);
        f.remove(key);
        assert_eq!(load(&f).foot_sound(&player(0., 16.)), Concrete);
    }
    let mut f = source(false);
    f.insert(
        "materials/metal_sign.vmt".into(),
        br#"UnlitGeneric { "$surfaceprop" "default_silent" }"#.to_vec(),
    );
    assert_eq!(load(&f).foot_sound(&player(0., 16.)), Silent);
    f.get_mut("19").unwrap()[34..36].fill(255);
    assert_eq!(load(&f).foot_sound(&player(0., 16.)), Concrete);
    let mut mdl = vec![0; 408];
    mdl[..4].copy_from_slice(b"IDST");
    mdl[308..312].copy_from_slice(&400u32.to_le_bytes());
    mdl[400..406].copy_from_slice(b"gravel");
    f.insert("models/test.mdl".into(), mdl);
    assert_eq!(Footing::model(&f, "models/test.mdl"), Gravel);
}

#[test]
fn surface_moves_with_train_and_water_depth_overrides_the_floor() {
    let f = source(false);
    let mut h = load(&f);
    h.add_rider(
        &f,
        &vec![("model", "*0"), ("origin", "256 0 0")],
        1,
        &Footings::compile(&f),
    )
    .unwrap();
    h.ride([(1, [64., 0., 8.])].into_iter());
    assert_eq!(h.foot_sound(&player(256., 16.)), Concrete);
    assert_eq!(h.foot_sound(&player(320., 24.)), Panel);
    h.position_trains([(1, [64., 0., -8.])].into_iter(), true);
    assert_eq!(
        h.foot_sound(&player(320., 24.)),
        Panel,
        "the platform just descended"
    );
    let p = player(320., 24.);
    assert!(h.trace(p.pos, add(p.pos, [0., 0., -6.]), STAND).time >= 1.);
    for contents in [WATER, SLIME] {
        h.solids[0].contents = contents;
        assert_eq!(h.foot_sound(&player(0., 12.)), Slosh);
        assert_eq!(h.foot_sound(&player(0., -16.)), Wade);
    }
}

#[test]
fn overhang_prefers_the_supporting_surface_and_seams_use_the_center() {
    let f = source(false);
    let surfaces = Footings::compile(&f);
    let mut b = Builder::new(&f, &surfaces).unwrap();
    b.model(0, ZERO, None).unwrap();
    b.model(0, [64., 0., -3.], None).unwrap();
    b.model(0, [-64., 0., 0.], None).unwrap();
    b.hulls.sounds[6..].fill(Metal);
    let h = b.finish().unwrap();
    assert_eq!(h.foot_sound(&player(36., 16.)), Panel);
    assert_eq!(h.foot_sound(&player(50., 13.)), Metal);
    assert_eq!(h.foot_sound(&player(-34., 16.)), Metal);
    assert_eq!(h.foot_sound(&player(-30., 16.)), Panel);
}

#[test]
fn inverted_ramps_contact_the_stance_height() {
    let mut h = load(&source(false));
    // Down-facing slope at the lower edge of the block. Its tangent plane
    // touches the high, positive-x corner of either stance.
    let n = [-0.8, 0., -0.6];
    h.planes[5] = Plane {
        normal: n,
        dist: 0.8 * 16. + 0.6 * 16.,
    };
    for (ducked, height) in [(1, DUCK), (0, STAND)] {
        let p = Player {
            ducked,
            ..player(-32., -16. - height)
        };
        assert_eq!(h.ramp_sound(&p, n), Some(Grate));
    }
}

fn dense(count: usize, spacing: f32) -> Hulls {
    let mut h = load(&source(false));
    let mut b = h.solids.pop().unwrap();
    h.nodes.clear();
    for i in 0..count {
        let x = i as f32 * spacing;
        b.bounds.lo[0] = x - 16.;
        b.bounds.hi[0] = x + 16.;
        h.solids.push(Solid { ..b });
    }
    h.build(0, count);
    h.event_root = h.nodes.len();
    h
}

#[test]
fn audio_budget_skips_far_subtrees_and_caps_overlapping_hulls() {
    for spacing in [64., 0.] {
        let h = dense(32768, spacing);
        let mut work = Budget::<true>(WORK);
        let mut visited = 0;
        let point = Bounds { lo: ZERO, hi: ZERO };
        h.visit(point, false, &mut work, |_, _| visited += 1);
        if spacing > 0. {
            assert_eq!(visited, 1);
            assert!(WORK - work.0 < 64);
            assert_eq!(h.foot_sound(&player(0., 16.)), Panel);
        } else {
            assert_eq!(work.0, 0);
            assert!(visited < WORK / 6);
            let mut limit = Budget::<true>(WORK);
            let incomplete = h.sweep_with([0., 0., 17.], [0., 0., 15.], point, false, &mut limit);
            assert_eq!(limit.0, 0);
            assert_eq!(incomplete.sound, Concrete);
            let mut physics = 0;
            h.query(point, false, |_, _| physics += 1);
            assert_eq!(physics, 32768, "only the cosmetic probe may bail out");
        }
    }
}

#[test]
#[ignore = "local Source maps and Steam mounts, CPU only"]
fn installed_surface_smoke() {
    for map in ["surf_anubis", "surf_nuclear", "surf_kitsune2"] {
        let (f, _) = crate::maps::load_level(map, false, true).unwrap();
        let world = crate::play::surf::Surf::scenery(&f).unwrap();
        let mut counts = [0usize; 256];
        for &id in &world.sounds {
            counts[id as usize] += 1;
        }
        let kinds = counts.iter().filter(|n| **n != 0).count();
        eprintln!(
            "{map}: {} collision planes, {kinds} sound families, {} non-default",
            world.planes.len(),
            world.sounds.len() - counts[0]
        );
        assert_eq!(world.planes.len(), world.sounds.len());
        assert!(kinds > 1);
        // Walkable contact locations distributed across the level. Count work,
        // not wall time, so even a busy development box gives useful results.
        let mut visits = Vec::new();
        for b in &world.solids {
            if b.contents & SOLID == 0 {
                continue;
            }
            let centre = scale(add(b.bounds.lo, b.bounds.hi), 0.5);
            let p = Player {
                pos: [centre[0], centre[1], b.bounds.hi[2]],
                ..Default::default()
            };
            let mut work = Budget::<true>(WORK);
            world.floor_material(&p, &mut work);
            visits.push(WORK - work.0);
        }
        visits.sort_unstable();
        assert!(!visits.is_empty());
        eprintln!(
            "{map}: {} floor probes; BVH node/plane budget units median {}, p99 {}, max {}, exhausted {}",
            visits.len(),
            visits[visits.len() / 2],
            visits[visits.len() * 99 / 100],
            visits.last().unwrap(),
            visits.iter().filter(|&&n| n == WORK).count()
        );
    }
}
