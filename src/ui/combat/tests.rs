// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use crate::ui::tick_tests::blank;

fn riders(n: u32) -> Vec<Rider> {
    (1..=n)
        .map(|id| Rider {
            id,
            team: if id % 2 == 1 { 1 } else { 2 },
            alive: true,
            balls: 5,
            fires: 2,
            ..Default::default()
        })
        .collect()
}
fn bomb(state: Flight, target: u32, owner: u32, pos: [f32; 3]) -> Object {
    Object {
        kind: Kind::Bomb,
        state,
        target,
        owner,
        pos,
        since_ms: 20_000,
        deadline_ms: 24_000,
        ..Default::default()
    }
}
fn shot(mode: Mode, n: u32) -> Snapshot {
    Snapshot {
        mode,
        now_ms: 21_000,
        until_ms: 100_000,
        round: 3,
        phase: Phase::Live,
        riders: riders(n),
        ..Default::default()
    }
}
fn view() -> View {
    View {
        fov: 90.,
        ..Default::default()
    }
}
fn look<'a>(s: &'a Snapshot, view: &'a View, scores: bool) -> Match<'a> {
    Match {
        boxes: 0,
        s,
        me: 1,
        client: None,
        browser: None,
        view,
        scores,
        picture: Picture::Own,
        since: 9000,
    }
}
fn drawn(s: &Snapshot, size: [f32; 2], scores: bool) -> Vec<crate::video::Quad> {
    let mut ui = blank();
    ui.resize(size);
    let view = view();
    ui.combat(&look(s, &view, scores), std::iter::empty());
    ui.verts
}

#[test]
fn nothing_on_the_screen_says_how_far_the_bomb_is() {
    let at = |pos| {
        let mut s = shot(Mode::Bomb, 6);
        s.objects = vec![bomb(Flight::Flying, 1, 2, pos)];
        drawn(&s, [1920., 1080.], false)
    };
    // In front of you, and behind you where the arrow points at it.
    assert_eq!(at([90., 20., 0.]), at([2700., 600., 0.]));
    assert_eq!(at([-60., 30., 0.]), at([-3000., 1500., 0.]));
    assert_ne!(at([-60., 30., 0.]), at([-60., -30., 0.]));
    // Nor is there anything in the middle but the crosshair.
    for [x, y, w, h, ..] in at([90., 20., 0.]) {
        let inside = x + w > 760. && x < 1160. && y + h > 400. && y < 760.;
        assert!(!inside || w <= 6. && h <= 6., "{x} {y} {w} {h}");
    }
}

#[test]
fn the_bar_marks_who_holds_the_bomb_whom_it_is_after_and_who_hit_it() {
    let view = view();
    let mut s = shot(Mode::Bomb, 6);
    s.objects = vec![bomb(Flight::Held, 4, 4, [0.; 3])];
    let m = look(&s, &view, false);
    assert_eq!(m.marks(4).holds, Some(0.75));
    assert!(m.marks(1).holds.is_none() && !m.marks(4).hunted);
    s.objects = vec![bomb(Flight::Flying, 3, 2, [0.; 3])];
    let m = look(&s, &view, false);
    assert!(m.marks(3).hunted && !m.marks(3).hit);
    assert!(m.marks(2).hit && !m.marks(2).hunted);
    assert!(!m.marks(1).hunted && !m.marks(1).hit);
    s.mode = Mode::Battle;
    assert!(!look(&s, &view, false).marks(3).hunted);
}

#[test]
fn sides_keep_their_places_and_a_free_for_all_lists_the_best_first() {
    let view = view();
    let mut s = shot(Mode::Battle, 6);
    let wins = [(0, 2), (1, 0), (0, 5), (3, 1), (1, 4), (0, 2)];
    for (r, (wins, kos)) in s.riders.iter_mut().zip(wins) {
        (r.wins, r.kos) = (wins, kos);
    }
    let ids = |s: &Snapshot, team| {
        let m = look(s, &view, false);
        m.order(team).iter().map(|r| r.id).collect::<Vec<_>>()
    };
    assert_eq!(ids(&s, 1), [1, 3, 5]);
    assert_eq!(ids(&s, 2), [2, 4, 6]);
    s.ffa = true;
    assert_eq!(ids(&s, 0), [4, 5, 2, 3, 1, 6]);
}

#[test]
fn everything_stays_on_the_screen_with_everybody_in() {
    for size in [[720., 480.], [1280., 720.], [1920., 1080.], [3440., 1440.]] {
        for mode in Mode::BOTH {
            for ffa in [false, true] {
                for scores in [false, true] {
                    for (i, phase) in [Phase::Warmup, Phase::Live, Phase::Result]
                        .into_iter()
                        .enumerate()
                    {
                        let mut s = shot(mode, 12);
                        s.ffa = ffa;
                        s.phase = phase;
                        s.riders[2 * i].alive = false;
                        s.riders[3].dizzy_until = s.now_ms + 900;
                        s.riders[0].weapon = Weapon::Stick;
                        s.riders.iter_mut().for_each(|r| r.wins = 12);
                        s.objects = vec![bomb(Flight::Latched, 3, 3, [200., 0., 0.])];
                        let quads = drawn(&s, size, scores);
                        assert!(quads.len() > 40);
                        for q in quads {
                            assert!(q.iter().all(|v| v.is_finite()));
                            // Soft light may reach over the edge; strokes
                            // are stored as an end and a direction.
                            if q[12] == 5. || q[12] == 3. {
                                continue;
                            }
                            let [x, y, w, h] = [q[0], q[1], q[2], q[3]];
                            assert!(
                                x >= -1.
                                    && y >= -1.
                                    && x + w <= size[0] + 1.
                                    && y + h <= size[1] + 1.,
                                "{size:?} {mode:?} ffa {ffa} board {scores}: {x} {y} {w} {h}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn there_are_five_places_for_balls_and_as_many_lit_as_you_have() {
    let count = |balls, fires| {
        let mut s = shot(Mode::Battle, 2);
        (s.riders[0].balls, s.riders[0].fires) = (balls, fires);
        let quads = drawn(&s, [1920., 1080.], false);
        let low = |q: &&crate::video::Quad| q[1] > 900. && q[0] < 400. && q[12] == 0.;
        let lit = |q: &&crate::video::Quad, c: Colour| q[4..7] == c[..3] && q[7] == 1.;
        let cream = [1., 0.97, 0.9, 1.];
        [
            quads.iter().filter(low).filter(|q| lit(q, cream)).count(),
            quads.iter().filter(low).filter(|q| lit(q, EMBER)).count(),
            quads.iter().filter(low).filter(|q| q[7] == 0.17).count(),
        ]
    };
    assert_eq!(count(5, 0), [5, 0, 0]);
    assert_eq!(count(3, 1), [2, 1, 2]);
    assert_eq!(count(0, 0), [0, 0, 5]);
}

#[test]
fn the_boxes_in_the_picture_are_explained_while_they_are_drawn() {
    let s = shot(Mode::Battle, 4);
    let view = view();
    for size in [[720., 480.], [1920., 1080.], [3440., 1440.]] {
        let count = |boxes| {
            let mut ui = blank();
            ui.resize(size);
            let mut m = look(&s, &view, false);
            m.boxes = boxes;
            ui.box_key(&m);
            for q in &ui.verts {
                assert!(q[0] >= 0. && q[1] >= 0. && q[0] + q[2] <= size[0] * 0.7);
            }
            ui.verts.len()
        };
        assert_eq!(count(0), 0);
        assert!(count(1) > 2 && count(3) > count(1) && count(15) > count(3));
    }
}
