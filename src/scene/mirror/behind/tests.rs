// SPDX-License-Identifier: GPL-2.0-or-later
use super::super::tests::{SIZE, eye, level};
use super::*;

fn asks(s: &Scene, at: V, mirror: &Mirror, flat: bool) -> Behind {
    s.behind(&eye(at), mirror, flat)
}
fn material(s: &mut Scene, group: usize) -> &mut Material {
    &mut s.lib.materials[s.groups[group].material]
}

#[test]
fn water_in_the_list_but_not_on_screen_costs_nothing() {
    let s = level();
    let none = Mirror::default();
    // Both pools end behind this eye. The list still has them.
    assert_eq!(asks(&s, [950., 0., 60.], &none, false), Behind::default());
    let seen = asks(&s, [0., 0., 300.], &none, false);
    assert_eq!((seen.picture, seen.glow), (1, 0));
    assert!(seen.part[0] < seen.part[2] && seen.part[1] < seen.part[3]);
}
#[test]
fn the_part_holds_the_water_and_what_ripples_reach() {
    let mut s = level();
    s.transparent = vec![(2, 0.)]; // the small high pool
    let view = eye([0., 0., 500.]);
    let r = on_screen(&s.mirrors.faces[1].corners, &view).unwrap();
    let still = s.behind(&view, &Mirror::default(), false).part;
    let place = [r[0], -r[3], r[2], -r[1]].map(|x| x * 0.5 + 0.5);
    for i in 0..4 {
        let out = if i < 2 {
            place[i] - still[i]
        } else {
            still[i] - place[i]
        };
        assert!((0.0..0.005).contains(&out), "{i}: {place:?} {still:?}");
    }
    // Ripples read a tenth of the screen away up to 512 units, then less. The
    // nearest corner is 546 away.
    material(&mut s, 2).surface.reflection[3] = 0.1;
    let wide = s.behind(&view, &Mirror::default(), false).part;
    let bend = still[0] - wide[0];
    assert!(
        (bend - 0.1 * 512. / 545.9).abs() < 1e-3,
        "{still:?} {wide:?}"
    );
    assert!(wide[1] >= 0. && wide[3] <= 1.);
}
#[test]
fn a_face_turned_away_asks_for_nothing() {
    let mut s = level();
    let none = Mirror::default();
    let up = Frustum::new(
        [400., 0., -100.],
        [0., 0., 1.],
        [0., -1., 0.],
        [-1., 0., 0.],
        1.,
        1.6,
        1600.,
    );
    assert_eq!(s.behind(&up, &none, false), Behind::default());
    // Unless it shows both sides.
    let m = material(&mut s, 1);
    m.surface.params[0] = (m.surface.params[0] as u32 | 1 << 22) as f32;
    assert_eq!(s.behind(&up, &none, false).picture, 1);
}
#[test]
fn reflections_from_the_screen_need_all_of_it() {
    let mut s = level();
    s.transparent = vec![(2, 0.)];
    let at = [0., 0., 500.];
    let all = [0., 0., 1., 1.];
    assert_eq!(asks(&s, at, &Mirror::default(), true).part, all);
    // With the mirrored picture there is no need to.
    let m = s.mirror(&eye(at), SIZE, 0., false);
    assert_ne!(asks(&s, at, &m, false).part, all);
    // A picture of other water does not help.
    s.mirrors.pools[1].dist += 1000.;
    assert_eq!(asks(&s, at, &m, false).part, all);
}
#[test]
fn glass_and_glows_ask_for_their_own() {
    let mut s = level();
    s.transparent = vec![(1, 0.)];
    let at = [0., 0., 300.];
    for (mode, picture, glow) in [(4, 1, 0), (10, 0, 1), (11, 0, 1), (5, 0, 0)] {
        material(&mut s, 1).mode = mode;
        let b = asks(&s, at, &Mirror::default(), false);
        assert_eq!((b.part, b.picture, b.glow), ([0.; 4], picture, glow));
    }
    material(&mut s, 1).mode = 4;
    s.groups[1].sky_layer = true;
    assert_eq!(asks(&s, at, &Mirror::default(), false), Behind::default());
}
