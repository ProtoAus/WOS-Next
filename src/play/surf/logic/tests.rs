// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

const TICK: f32 = 1. / 64.;
fn map<'a>(trigger: &[(&'a str, &'a str)]) -> Vec<Entity<'a>> {
    let mut touched = vec![("classname", "trigger_multiple"), ("model", "*1")];
    touched.extend(trigger);
    vec![
        vec![("classname", "worldspawn")],
        vec![
            ("classname", "light_rt"),
            ("targetname", "Flash"),
            ("origin", "1 2 3"),
            ("spawnflags", "1"),
        ],
        vec![
            ("classname", "func_tracktrain"),
            ("targetname", "train"),
            ("origin", "0 0 0"),
            ("target", "a"),
            ("startspeed", "64"),
            ("height", "4"),
        ],
        vec![
            ("classname", "path_track"),
            ("targetname", "a"),
            ("target", "b"),
            ("origin", "0 0 0"),
        ],
        vec![
            ("classname", "path_track"),
            ("targetname", "b"),
            ("target", "c"),
            ("origin", "32 0 0"),
            ("speed", "32"),
        ],
        vec![
            ("classname", "path_track"),
            ("targetname", "c"),
            ("origin", "32 32 0"),
        ],
        vec![
            ("classname", "light_rt"),
            ("targetname", "rider"),
            ("parentname", "train"),
            ("origin", "0 0 10"),
        ],
        touched,
    ]
}
fn run(logic: &mut Logic, seconds: f32) {
    for _ in 0..(seconds / TICK) as usize {
        logic.tick(TICK, [100., 0., 0.]);
    }
}
fn near(a: V, b: V) {
    let d = sub(a, b);
    assert!(dot(d, d) < 0.01, "{a:?} is not {b:?}");
}
fn pos(logic: &Logic, lamp: usize) -> V {
    logic.lamps(1., [100., 0., 0.]).nth(lamp).unwrap().pos
}

#[test]
fn a_lamp_is_switched_and_carried_by_the_player_after_its_delay() {
    let ents = map(&[
        (
            "OnStartTouch",
            "flash\u{1b}SetParent\u{1b}!activator\u{1b}0\u{1b}-1",
        ),
        ("OnStartTouch", "flash,SetLocalOrigin,0 0 48,0,-1"),
        ("OnStartTouch", "flash,Toggle,,1,-1"),
        ("OnStartTouch", "flash,SetLightColor,255 0 0,1,-1"),
        ("OnStartTouch", "flash,Kill,,0,-1"),
        ("OnStartTouch", "nobody,TurnOn,,0,-1"),
    ]);
    let (mut logic, deeds) = Logic::read(&ents);
    let deeds = &deeds[&7];
    assert_eq!(deeds.len(), 4, "unknown inputs and names do nothing");
    near(pos(&logic, 0), [1., 2., 3.]);
    logic.touch(deeds);
    run(&mut logic, 0.5);
    let lamp = logic.lamps(1., [100., 0., 0.]).next().unwrap();
    near(lamp.pos, [100., 0., 48.]);
    assert!(!lamp.on && lamp.colour.is_none());
    run(&mut logic, 0.6);
    let lamp = logic.lamps(1., [100., 0., 0.]).next().unwrap();
    assert!(lamp.on && lamp.colour == Some([1., 0., 0.]));
    logic.restart();
    let lamp = logic.lamps(1., [100., 0., 0.]).next().unwrap();
    near(lamp.pos, [1., 2., 3.]);
    assert!(!lamp.on && lamp.colour.is_none());
}

#[test]
fn a_train_follows_its_path_at_each_nodes_speed_and_stops_at_its_end() {
    let ents = map(&[("OnTrigger", "train,StartForward,,0,-1")]);
    let (mut logic, deeds) = Logic::read(&ents);
    near(pos(&logic, 1), [0., 0., 14.]);
    logic.touch(&deeds[&7]);
    run(&mut logic, 0.25);
    near(pos(&logic, 1), [16., 0., 14.]);
    // From the corner on at half the speed.
    run(&mut logic, 0.75);
    near(pos(&logic, 1), [32., 16., 14.]);
    run(&mut logic, 5.);
    near(pos(&logic, 1), [32., 32., 14.]);
    let (_, shift) = logic.trains(1.).next().unwrap();
    near(shift, [32., 32., 4.]);
    // And back, also from a saved place.
    let saved = logic.state.clone();
    logic.state.trains[0].forward = false;
    logic.state.trains[0].speed = 32.;
    run(&mut logic, 0.25);
    let back = pos(&logic, 1);
    assert!(back[1] < 32. && back[0] == 32., "{back:?}");
    logic.state = saved;
    near(pos(&logic, 1), [32., 32., 14.]);
}

#[test]
fn between_two_ticks_a_train_glides_but_a_jump_is_not_drawn() {
    let ents = map(&[
        ("OnTrigger", "train,StartForward,,0,-1"),
        ("OnStartTouch", "train,TeleportToPathNode,c,1,-1"),
        ("OnStartTouch", "!activator,AddCollectible,,0,-1"),
    ]);
    let (mut logic, deeds) = Logic::read(&ents);
    logic.touch(&deeds[&7]);
    run(&mut logic, 0.25);
    let x = |l: &Logic, part| l.trains(part).next().unwrap().1[0];
    assert!((x(&logic, 0.) - 15.).abs() < 0.01 && (x(&logic, 0.5) - 15.5).abs() < 0.01);
    assert_eq!(logic.state.collected, 1);
    run(&mut logic, 1.);
    near(pos(&logic, 1), [32., 32., 14.]);
}

#[test]
fn maps_without_real_time_lamps_have_no_logic() {
    let mut ents = map(&[("OnTrigger", "train,StartForward,,0,-1")]);
    ents.retain(|e| field(e, "classname") != "light_rt");
    let (mut logic, deeds) = Logic::read(&ents);
    assert!(deeds.is_empty());
    logic.tick(TICK, ZERO);
    logic.restart();
    assert!(logic.trains(1.).next().is_none() && logic.riders(&ents).is_empty());
}
