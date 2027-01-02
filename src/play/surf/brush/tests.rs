// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
mod sound;

fn box_map(wide: bool) -> Files {
    let mut f = Files::new();
    let mut model = vec![0; 48];
    model[36..40].copy_from_slice(&(-1i32).to_le_bytes());
    f.insert("14".into(), model);
    f.insert("5".into(), vec![]);
    let mut leaf = vec![0; 32];
    leaf[26] = 1;
    f.insert("10".into(), leaf);
    f.insert("17".into(), vec![0; if wide { 4 } else { 2 }]);
    let stride = if wide { 16 } else { 8 };
    if wide {
        f.insert("@wide17".into(), vec![1]);
        f.insert("@wide19".into(), vec![1]);
    }
    let mut planes = vec![0; 140];
    let mut sides = vec![0; 7 * stride];
    // Last side is a degenerate bevel; it cannot replace the real X bounds.
    for (i, (axis, sign, d)) in [
        (0, 1., 32.),
        (0, -1., 32.),
        (1, 1., 40.),
        (1, -1., 40.),
        (2, 1., 16.),
        (2, -1., 16.),
        (0, 1., -128.),
    ]
    .into_iter()
    .enumerate()
    {
        let p = &mut planes[20 * i..];
        p[4 * axis..4 * axis + 4].copy_from_slice(&(sign as f32).to_le_bytes());
        p[12..16].copy_from_slice(&(d as f32).to_le_bytes());
        sides[i * stride] = i as u8;
    }
    sides[6 * stride + if wide { 12 } else { 6 }] = 1;
    f.insert("1".into(), planes);
    f.insert("19".into(), sides);
    let mut brush = vec![0; 12];
    brush[4] = 7;
    brush[8] = 2; // CONTENTS_WINDOW is player-solid.
    f.insert("18".into(), brush);
    f
}

#[test]
fn momentum_teleport_only_arms_named_entry_triggers() {
    use crate::play::surf::{Event, triggers};
    let mut f = box_map(false);
    f.get_mut("14").unwrap().extend_from_within(..);
    let sounds = Footings::default();
    for (key, value, enabled) in [
        ("VelocityMode", "1", true),
        ("ProgressTeleport", "1", true),
        ("TeleportOnEndTouch", "1", false),
        ("StartDisabled", "1", false),
    ] {
        let ents = vec![
            vec![
                ("classname", "info_teleport_destination"),
                ("targetname", "stage2"),
                ("origin", "12 34 56"),
            ],
            vec![
                ("classname", "trigger_momentum_teleport"),
                ("model", "*1"),
                ("target", "stage2"),
                (key, value),
            ],
        ];
        let mut b = Builder::new(&f, &sounds).unwrap();
        let (t, _) = {
            let mut names = crate::play::surf::names::Reader::new(&ents).unwrap();
            triggers::read(&ents, &mut b, &mut Default::default(), &mut names, &[]).unwrap()
        };
        assert_eq!(t.len(), usize::from(enabled), "{key}");
        assert_eq!(t.iter().any(|t| t.newer), enabled);
        if enabled {
            // Its own target comes before the last progress trigger.
            assert!(matches!(t[0].event, Event::Teleport { .. }));
        }
    }
}

/// Triggers that all have the same box, at places of their own. The middle of
/// its model is 16 above the origin.
fn trigger_map(triggers: &[&[(&str, &str)]]) -> crate::play::surf::Surf {
    crate::play::surf::Surf::read(&trigger_files(triggers)).unwrap()
}
fn trigger_files(triggers: &[&[(&str, &str)]]) -> Files {
    let mut f = box_map(false);
    let bounds: Vec<u8> = [-32f32, -40., -16., 32., 40., 48.]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let mut models = 0;
    let mut text = String::new();
    let world = [("classname", "worldspawn")];
    let start = [("classname", "info_player_start"), ("origin", "0 0 200")];
    for e in [&world[..], &start]
        .into_iter()
        .chain(triggers.iter().copied())
    {
        text += "{\n";
        for (k, v) in e {
            text += &format!("\"{k}\" \"{v}\"\n");
        }
        if field_of(e, "classname").starts_with("trigger") {
            models += 1;
            text += &format!("\"model\" \"*{models}\"\n");
            let list = f.get_mut("14").unwrap();
            list.extend_from_within(..48);
            list[48 * models..48 * models + 24].copy_from_slice(&bounds);
        }
        text += "}\n";
    }
    f.insert("0".into(), text.into_bytes());
    f
}
/// A flat piece of terrain, 128 wide and 300 above the ground, facing up.
fn add_terrain(f: &mut Files) {
    fn bytes<const N: usize, T>(list: &[T], le: fn(&T) -> [u8; N]) -> Vec<u8> {
        list.iter().flat_map(le).collect()
    }
    let corners = [
        [-64f32, -64., 300.],
        [-64., 64., 300.],
        [64., 64., 300.],
        [64., -64., 300.],
    ];
    f.insert(
        "3".into(),
        bytes(corners.as_flattened(), |v| v.to_le_bytes()),
    );
    f.insert(
        "12".into(),
        bytes(&[0u16, 1, 1, 2, 2, 3, 3, 0], |v| v.to_le_bytes()),
    );
    f.insert("13".into(), bytes(&[0i32, 1, 2, 3], |v| v.to_le_bytes()));
    f.insert("7".into(), vec![0; 56]);
    f.get_mut("7").unwrap()[8] = 4;
    f.insert("33".into(), vec![0; 20 * 9]);
    f.get_mut("14").unwrap()[44] = 1;
    let mut piece = vec![0; 176];
    piece[..12].copy_from_slice(&bytes(&corners[0], |v| v.to_le_bytes()));
    piece[20] = 1;
    piece[32] = 1;
    f.insert("26".into(), piece);
}
fn field_of<'a>(e: &[(&str, &'a str)], key: &str) -> &'a str {
    e.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}
fn step_in(map: &mut crate::play::surf::Surf, pos: V, vel: V) -> crate::play::Player {
    let mut p = crate::play::Player {
        pos,
        vel,
        pitch: 11.,
        yaw: 33.,
        ..Default::default()
    };
    map.triggers(pos, &mut p, 62., &crate::play::Cmd::native_defaults());
    p
}

#[test]
fn a_relative_teleport_counts_from_the_middle_of_its_trigger() {
    let mut map = trigger_map(&[&[
        ("classname", "trigger_teleport_relative"),
        ("teleportoffset", "100 -50 -342"),
        ("origin", "512 0 0"),
    ]]);
    // One unit up, as out of every teleport.
    let out = [512. + 100., -50., 16. - 342. + 1.];
    for side in [-8., 0., 8.] {
        let p = step_in(&mut map, [512. + side, side, 0.], [900., -40., -300.]);
        assert_eq!((p.pos, p.vel, p.pitch, p.yaw), (out, ZERO, 11., 33.));
        assert_eq!(p.teleports, 1);
    }
    assert_eq!(map.rules(), 1);
}

#[test]
fn a_progress_teleport_leads_to_the_last_progress_trigger() {
    let progress = |to, origin| {
        [
            ("classname", "trigger_momentum_progress"),
            ("teleport_destination", to),
            ("origin", origin),
        ]
    };
    let place = |name, origin| {
        [
            ("classname", "info_teleport_destination"),
            ("targetname", name),
            ("origin", origin),
            ("angles", "0 90 0"),
        ]
    };
    let back = [
        ("classname", "trigger_momentum_teleport"),
        ("ProgressTeleport", "1"),
        ("VelocityMode", "1"),
        ("spawnflags", "4097"),
        ("origin", "512 0 0"),
    ];
    let mut map = trigger_map(&[
        &progress("first", "1024 0 0"),
        &progress("second", "2048 0 0"),
        &back,
        &place("first", "10 20 30"),
        &place("second", "40 50 60"),
    ]);
    let fall = |map: &mut _| step_in(map, [512., 0., 0.], [0., 0., -500.]);
    // Nowhere to go back to yet.
    assert_eq!(fall(&mut map).teleports, 0);
    step_in(&mut map, [1024., 0., 0.], ZERO);
    let p = fall(&mut map);
    assert_eq!((p.pos, p.vel, p.yaw), ([10., 20., 31.], ZERO, 90.));
    let saved = map.moment().unwrap();
    step_in(&mut map, [2048., 0., 0.], ZERO);
    assert_eq!(fall(&mut map).pos, [40., 50., 61.]);
    map.resume(&saved);
    assert_eq!(fall(&mut map).pos, [10., 20., 31.]);
    map.restart();
    assert_eq!(fall(&mut map).teleports, 0);

    // A target of its own comes first.
    let mut own = back.to_vec();
    own.push(("target", "second"));
    let mut map = trigger_map(&[
        &progress("first", "1024 0 0"),
        &own,
        &place("first", "10 20 30"),
        &place("second", "40 50 60"),
    ]);
    step_in(&mut map, [1024., 0., 0.], ZERO);
    assert_eq!(fall(&mut map).pos, [40., 50., 61.]);
}

/// One tick with the player at this place: how often they were teleported.
fn stay(map: &mut crate::play::surf::Surf, x: f32) -> i32 {
    let p = step_in(map, [x, 0., 0.], ZERO);
    map.names.tick(crate::play::Cmd::native_defaults().dt, 0);
    p.teleports as i32
}
const AWAY: f32 = -4096.;
const START: [(&str, &str); 3] = [
    ("classname", "info_teleport_destination"),
    ("targetname", "start"),
    ("origin", "10 20 30"),
];
fn named<'a>(name: &'a str, wanted: &'a str, negated: &'a str) -> [(&'a str, &'a str); 4] {
    [
        ("classname", "filter_activator_name"),
        ("targetname", name),
        ("filtername", wanted),
        ("Negated", negated),
    ]
}
fn back<'a>(filter: &'a str, origin: &'a str) -> [(&'a str, &'a str); 4] {
    [
        ("classname", "trigger_teleport"),
        ("target", "start"),
        ("filtername", filter),
        ("origin", origin),
    ]
}

#[test]
fn whoever_comes_back_by_a_name_they_got_on_the_way_is_sent_to_the_start() {
    // bhop_futile's chain: leaving the first block gives the name that the
    // teleport in the same place asks for.
    let mut map = trigger_map(&[
        &[
            ("classname", "trigger_multiple"),
            ("origin", "512 0 0"),
            ("OnEndTouch", "!activator,AddOutput,targetname Block2,0,-1"),
        ],
        &back("asks", "512 0 0"),
        &named("asks", "block2", "0"),
        &START,
    ]);
    assert_eq!(map.rules(), 2);
    for _ in 0..20 {
        assert_eq!(stay(&mut map, 512.), 0);
    }
    assert_eq!(stay(&mut map, AWAY), 0);
    let saved = map.moment().unwrap();
    assert_eq!(stay(&mut map, 512.), 1);
    map.restart();
    assert_eq!(stay(&mut map, 512.), 0);
    map.resume(&saved);
    assert_eq!(stay(&mut map, 512.), 1);
}

#[test]
fn a_run_starts_with_the_name_from_where_the_map_lets_people_in() {
    // surf_lt_unicorn calls everybody "default" where they come into the map.
    // Without that the end of the first stage leads back to its start.
    for (place, named_there) in [("0 0 200", true), ("1024 0 0", false)] {
        let mut map = trigger_map(&[
            &[
                ("classname", "trigger_multiple"),
                ("origin", place),
                (
                    "OnStartTouch",
                    "!activator,AddOutput,targetname default,0,-1",
                ),
            ],
            &back("is_default", "512 0 0"),
            &named("is_default", "default", "0"),
            &START,
        ]);
        map.restart();
        assert_eq!(stay(&mut map, 512.), i32::from(named_there));
    }
}

#[test]
fn names_come_after_their_delay_and_as_often_as_the_map_allows() {
    let give = |row| {
        [
            ("classname", "trigger_multiple"),
            ("origin", "1024 0 0"),
            ("OnStartTouch", row),
        ]
    };
    let build = |row| {
        trigger_map(&[
            &give(row),
            &[
                ("classname", "trigger_multiple"),
                ("origin", "2048 0 0"),
                ("OnTrigger", "!activator,AddOutput,targetname other,0,-1"),
            ],
            &back("asks", "512 0 0"),
            &named("asks", "one*", "0"),
            &START,
        ])
    };
    // 0.1 s are seven ticks of 15 ms, and the one that steps in.
    let mut map = build("!activator,AddOutput,targetname one_way,0.1,-1");
    stay(&mut map, 1024.);
    let ticks = (1..40).find(|_| stay(&mut map, 512.) == 1);
    assert_eq!(ticks, Some(8));
    // Staying in the other one takes the name away again and again.
    let mut map = build("!activator,AddOutput,targetname one_way,0,1");
    stay(&mut map, 1024.);
    assert_eq!(stay(&mut map, 512.), 1);
    stay(&mut map, 2048.);
    assert_eq!(stay(&mut map, 512.), 0);
    // Only once.
    stay(&mut map, 1024.);
    assert_eq!(stay(&mut map, 512.), 0);
}

#[test]
fn filters_can_be_turned_around_put_together_and_ask_each_other() {
    let give = |to, what| {
        [
            ("classname", "trigger_multiple"),
            ("origin", "1024 0 0"),
            (to, what),
        ]
    };
    let rename = "!activator,AddOutput,targetname vip,0,-1";
    let both = [
        ("classname", "filter_multi"),
        ("targetname", "both"),
        ("filtertype", "0"),
        ("Filter01", "no_vip"),
        ("Filter02", "player"),
    ];
    let player = [
        ("classname", "filter_activator_class"),
        ("targetname", "player"),
        ("filterclass", "player"),
    ];
    for filter in ["no_vip", "both"] {
        let mut map = trigger_map(&[
            &give("OnStartTouch", rename),
            &back(filter, "512 0 0"),
            &named("no_vip", "vip", "1"),
            &both,
            &player,
            &START,
        ]);
        assert_eq!(stay(&mut map, 512.), 1, "{filter}");
        stay(&mut map, 1024.);
        assert_eq!(stay(&mut map, 512.), 0, "{filter}");
    }
    // A trigger asks a filter, and its answer gives the name.
    let mut answer = named("nobody", "", "0").to_vec();
    answer.push(("OnPass", rename));
    let mut map = trigger_map(&[
        &give("OnStartTouch", "nobody,TestActivator,,0,-1"),
        &answer,
        &back("is_vip", "512 0 0"),
        &named("is_vip", "vip", "0"),
        &START,
    ]);
    assert_eq!(stay(&mut map, 512.), 0);
    stay(&mut map, 1024.);
    assert_eq!(stay(&mut map, 512.), 1);
}

#[test]
fn nobody_is_asked_for_a_name_that_cannot_be_known() {
    let rename = "!activator,AddOutput,targetname vip,0,-1";
    let sure = [
        ("classname", "trigger_multiple"),
        ("origin", "1024 0 0"),
        ("OnStartTouch", rename),
    ];
    let button = [
        ("classname", "func_button"),
        ("origin", "4096 0 0"),
        ("OnPressed", rename),
    ];
    let mut switched = sure.to_vec();
    switched.extend([("targetname", "door"), ("origin", "3072 0 0")]);
    let switch = [
        ("classname", "trigger_multiple"),
        ("origin", "2048 0 0"),
        ("OnStartTouch", "door,Disable,,0,-1"),
    ];
    let none: &[(&str, &str)] = &START;
    for (one, two, rules) in [(none, none, 2), (&button, none, 0), (&switched, &switch, 0)] {
        let mut map = trigger_map(&[
            &sure,
            one,
            two,
            &back("no_vip", "512 0 0"),
            &named("no_vip", "vip", "1"),
            &START,
        ]);
        assert_eq!(map.rules(), rules);
        assert_eq!(stay(&mut map, 512.), i32::from(rules == 2));
    }
    // A filter that doesn't exist keeps nobody out.
    let mut map = trigger_map(&[&back("gone", "512 0 0"), &START]);
    assert_eq!((stay(&mut map, 512.), map.rules()), (1, 2));
}

#[test]
fn speed_pads_follow_their_own_mode_and_the_rider_steers_all_but_the_first() {
    use crate::play::{Cmd, Player, surf::Surf};
    let mut f = box_map(false);
    f.get_mut("14").unwrap().extend_from_within(..);
    let pad = |keys: &[(&str, &str)]| {
        let mut text = String::from(
            r#"{
"classname" "worldspawn"
}
{
"classname" "info_player_start"
"origin" "0 0 200"
}
{
"classname" "trigger_setspeed"
"model" "*1"
"spawnflags" "4097"
"origin" "512 0 0"
"#,
        );
        for (k, v) in keys {
            text += &format!("\"{k}\" \"{v}\"\n");
        }
        let mut f = f.clone();
        f.insert("0".into(), (text + "}").into_bytes());
        Surf::read(&f).unwrap()
    };
    let touch = |map: &mut Surf, vel: V, yaw: f32| {
        let mut p = Player {
            pos: [512., 0., 0.],
            vel,
            yaw,
            ..Default::default()
        };
        map.triggers(p.pos, &mut p, 62., &Cmd::native_defaults());
        p.vel
    };
    let near = |a: V, b: V| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    // surf_courtyard's own pads: two keys and no angle.
    let mut map = pad(&[("HorizontalSpeedMode", "2"), ("HorizontalSpeed", "2000")]);
    for (x, y) in [(1f32, 0f32), (0., 1.), (-0.6, 0.8), (0., -1.), (-1., 0.)] {
        for speed in [1., 320.] {
            let v = touch(&mut map, [x * speed, y * speed, -7.], 33.);
            assert!(near(v, [x * 2000., y * 2000., -7.]), "{v:?}");
        }
        // Faster than the pad stays faster.
        assert!(near(
            touch(&mut map, [x * 2600., y * 2600., 0.], 0.),
            [x * 2600., y * 2600., 0.]
        ));
    }
    // Standing still: the way you look.
    assert!(near(touch(&mut map, ZERO, 90.), [0., 2000., 0.]));
    assert_eq!(map.rules(), 1);

    let slow = [("HorizontalSpeedMode", "3"), ("HorizontalSpeed", "100")];
    assert!(near(
        touch(&mut pad(&slow), [0., -900., 5.], 0.),
        [0., -100., 5.]
    ));
    let exact = [
        ("HorizontalSpeedMode", "1"),
        ("HorizontalSpeed", "300"),
        ("VerticalSpeedMode", "2"),
        ("VerticalSpeed", "250"),
    ];
    assert!(near(
        touch(&mut pad(&exact), [0., -900., 5.], 0.),
        [0., -300., 250.]
    ));
    let lift = [
        ("HorizontalSpeedMode", "4"),
        ("VerticalSpeedMode", "1"),
        ("VerticalSpeed", "700"),
    ];
    assert!(near(
        touch(&mut pad(&lift), [30., -40., 5.], 0.),
        [30., -40., 700.]
    ));
    // The one with a direction is what it always was.
    let own = [
        ("HorizontalSpeedMode", "0"),
        ("HorizontalSpeed", "500"),
        ("HorizontalSpeedAngle", "0 90 0"),
        ("VerticalSpeedMode", "4"),
        ("VerticalSpeed", "9"),
    ];
    let mut map = pad(&own);
    assert!(near(touch(&mut map, [30., -40., 5.], 0.), [0., 500., 5.]));
    assert_eq!(map.rules(), 0);
}

#[test]
fn translated_solid_and_trigger_have_distinct_swept_hulls() {
    for wide in [false, true] {
        let f = box_map(wide);
        let sounds = Footings::default();
        let mut b = Builder::new(&f, &sounds).unwrap();
        for i in 0..8 {
            b.model(0, [i as f32 * 256., 0., 0.], None).unwrap();
        }
        b.model(0, [128., 0., 0.], Some(9)).unwrap();
        let h = b.finish().unwrap();
        let fall = h.trace([256., 0., 32.], [256., 0., 0.], 62.);
        assert!(!fall.stuck && (fall.time - 0.49902344).abs() < 0.00001);
        assert_eq!(fall.normal, [0., 0., 1.]);
        assert!(h.trace([0., 0., -70.], [0., 0., -68.], 62.).stuck);
        assert!(!h.trace([0., 0., -70.], [0., 0., -68.], 45.).stuck);
        assert_eq!(h.trace([128., 0., 32.], [128., 0., 0.], 62.).time, 1.);
        let mut events = vec![3];
        h.events([128., 0., 0.], 62., &mut events);
        assert_eq!(events, vec![9]);
        h.events([256., 0., 0.], 62., &mut events);
        assert!(events.is_empty());
    }
}

#[test]
fn contradictory_axial_sides_are_empty_not_player_sized_obstacles() {
    for wide in [false, true] {
        let mut f = box_map(wide);
        f.get_mut("1").unwrap()[12..16].copy_from_slice(&(-36f32).to_le_bytes());
        let sounds = Footings::default();
        let mut b = Builder::new(&f, &sounds).unwrap();
        b.model(0, ZERO, None).unwrap();
        assert!(b.hulls.solids.is_empty() && b.hulls.planes.is_empty());
        // All-empty maps still fail the world guard.
        assert!(b.finish().is_err());
    }
}

#[test]
fn moving_out_of_a_brush_is_not_an_all_solid_trace() {
    let f = box_map(false);
    let sounds = Footings::default();
    let mut builder = Builder::new(&f, &sounds).unwrap();
    builder.model(0, ZERO, None).unwrap();
    let h = builder.finish().unwrap();
    let stuck = h.trace(ZERO, ZERO, STAND);
    assert!(stuck.stuck && stuck.all_solid && stuck.time == 0.);
    let out = h.trace(ZERO, [0., 0., 50.], STAND);
    assert!(out.stuck && !out.all_solid && out.time == 1.);
    // The origin enters the horizontal slab at t=.5, but only enters the
    // x slab at t=.6. Epsilon backoff would make x appear to enter first.
    let hit = h.trace([48.03, 0., 17.], [47.98, 0., 15.], STAND);
    assert_eq!(hit.normal, [1., 0., 0.]);
    assert_eq!(hit.distance, 32.);
    assert!(hit.contact > 0.59 && hit.time == 0.);
}

#[test]
fn contents_are_translated_and_nonsolid_volumes_do_not_block_walking() {
    for (bits, expected) in [(0x20_u32, WATER), (0x10, SLIME), (0x20000000, LADDER)] {
        let mut f = box_map(false);
        let sounds = Footings::default();
        let mut hulls = Builder::new(&f, &sounds).unwrap();
        hulls.model(0, [256., 0., 0.], None).unwrap();
        let mut h = hulls.finish().unwrap();
        assert_eq!(h.contents([256., 0., 0.]), SOLID);
        f.get_mut("18").unwrap()[8..12].copy_from_slice(&bits.to_le_bytes());
        let mut volume = Builder::new(&f, &sounds).unwrap();
        volume.model(0, ZERO, None).unwrap();
        // Add a separate solid to the same builder so the map can be admitted.
        let mut solid = h.solids.pop().unwrap();
        let offset = volume.hulls.planes.len();
        solid.start += offset;
        solid.end += offset;
        volume.hulls.planes.extend(h.planes);
        volume.hulls.sounds.extend(h.sounds);
        volume.hulls.solids.push(solid);
        let world = volume.finish().unwrap();
        assert_eq!(world.contents(ZERO), expected);
        assert_eq!(world.contents([0., 0., 17.]), 0);
        let from = [49., 0., 0.];
        let to = [47., 0., 0.];
        assert_eq!(world.trace(from, to, STAND).time, 1.);
        let hit = world.sweep(from, to, [-16., -16., 0.], [16., 16., STAND], true);
        assert_eq!(hit.time < 1., expected == LADDER);
    }
}

#[test]
fn malformed_collision_data_cannot_reach_the_mover() {
    for bad in [
        "cycle",
        "invalid ref",
        "non-finite",
        "short sides",
        "plane index",
    ] {
        let mut f = box_map(false);
        match bad {
            "cycle" => {
                f.insert("5".into(), vec![0; 32]);
                f.get_mut("14").unwrap()[36..40].fill(0);
            }
            "invalid ref" => f.get_mut("17").unwrap()[0] = 255,
            "non-finite" => {
                f.get_mut("1").unwrap()[12..16].copy_from_slice(&f32::NAN.to_le_bytes())
            }
            "short sides" => f.get_mut("19").unwrap().truncate(55),
            _ => f.get_mut("19").unwrap()[0] = 255,
        }
        assert!(
            Builder::new(&f, &Footings::default())
                .and_then(|mut b| b.model(0, [0.; 3], None))
                .is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_solid_on_a_train_blocks_where_the_train_is_now() {
    let f = box_map(false);
    let sounds = Footings::default();
    let mut b = Builder::new(&f, &sounds).unwrap();
    b.model(0, [0.; 3], None).unwrap();
    let mut h = b.finish().unwrap();
    let door = vec![("model", "*0"), ("origin", "256 0 0")];
    h.add_rider(&f, &door, 5, &sounds).unwrap();
    let fall = |h: &Hulls, x: f32| h.trace([x, 0., 32.], [x, 0., 0.], 62.);
    let still = fall(&h, 0.);
    let first = fall(&h, 256.);
    assert!((first.time - still.time).abs() < 1e-5 && first.normal == still.normal);
    // Another train changes nothing. Its own takes it eight units up.
    h.ride([(4, [900., 0., 0.]), (5, [256., 0., 8.])].into_iter());
    assert_eq!(fall(&h, 256.).time, 1.);
    let moved = fall(&h, 512.);
    assert!((moved.time - (still.time - 0.25)).abs() < 1e-4);
    assert!((moved.distance - (still.distance + 8.)).abs() < 1e-3);
    assert_eq!(fall(&h, 0.).time, still.time);
    let inside = h.trace([512., 0., 8.], [512., 0., 8.], 62.);
    assert!(inside.stuck);
}

/// Solid for everyone who plays now, and only from above for recordings from
/// before, which have the name that the map had then.
#[test]
fn terrain_is_solid_and_old_recordings_keep_the_old_ground() {
    use crate::play::surf::Surf;
    let blocked = |map: &Surf, from: f32, to: f32| {
        let h = map.hulls.trace([0., 0., from], [0., 0., to], 62.);
        h.time < 1.
    };
    let pad = [
        ("classname", "trigger_teleport_relative"),
        ("origin", "512 0 0"),
        ("teleportoffset", "100 -50 -342"),
    ];
    for (events, old) in [(&[&START[..]][..], 0), (&[&pad[..], &START], 1)] {
        let mut f = trigger_files(events);
        assert_eq!(Surf::read(&f).unwrap().rules(), old);
        add_terrain(&mut f);
        let (now, then) = (Surf::read(&f).unwrap(), Surf::read_thin(&f).unwrap());
        assert_eq!((now.rules(), then.rules()), (3, old));
        assert!(blocked(&now, 330., 280.) && blocked(&then, 330., 280.));
        assert!(blocked(&now, 200., 260.) && !blocked(&then, 200., 260.));
    }
    // A map that asks for names has one name for both.
    let mut f = trigger_files(&[&back("gone", "512 0 0"), &START]);
    add_terrain(&mut f);
    assert_eq!(Surf::read(&f).unwrap().rules(), 2);
    assert_eq!(Surf::read_thin(&f).unwrap().rules(), 2);
}
