// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;

const SIZES: [[f32; 2]; 5] = [
    [720., 480.],
    [1280., 720.],
    [1920., 1200.],
    [2560., 1440.],
    [3840., 2160.],
];

fn open(size: [f32; 2]) -> Console {
    let mut c = Console::new("hudtest", false);
    c.resize(size);
    c.run("hud_edit");
    assert!(c.hud.open && c.captured());
    // Out of the way of the parts.
    c.hud.corner = Some([size[0] * 0.55, size[1]]);
    c
}
fn mouse(c: &mut Console, kind: i32, key: i32, [x, y]: [f32; 2], shift: bool) {
    let mut e = Event::sample(0, kind, "");
    (e.key, e.x, e.y) = (key, x, y);
    e.ctrl = i32::from(shift) * SHIFT;
    e.clicks = i32::from(kind != 5);
    c.event(&e);
}
fn click(c: &mut Console, key: i32, at: [f32; 2]) {
    mouse(c, 6, key, at, false);
    mouse(c, 7, key, at, false);
}
fn rect(c: &Console, part: Part) -> Rect {
    Place::new(c).spot(part).rect
}
fn middle([x, y, w, h]: Rect) -> [f32; 2] {
    [x + w * 0.5, y + h * 0.5]
}
/// Drag a part by its middle until its corner would be at `to`.
fn drag(c: &mut Console, part: Part, to: [f32; 2], shift: bool) {
    let r = rect(c, part);
    let a = middle(r);
    assert_eq!(c.hud_hit(a[0], a[1]), Hit::Part(part), "{:?}", c.screen());
    mouse(c, 6, 1, a, shift);
    let b = [a[0] + to[0] - r[0], a[1] + to[1] - r[1]];
    mouse(c, 5, 0, [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5], shift);
    mouse(c, 5, 0, b, shift);
    mouse(c, 7, 1, b, shift);
    assert!(c.hud.drag.is_none() && c.hud.guides == [None; 2]);
}
fn errors(c: &Console) -> usize {
    c.lines.iter().filter(|l| l.contains("error")).count()
}
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}
/// Everything the menu can write.
fn values(c: &Console) -> Vec<(String, String)> {
    c.vars
        .iter()
        .map(|(k, v)| (k.clone(), v.text.clone()))
        .collect()
}

#[test]
fn a_part_dragged_to_an_edge_or_corner_stays_there_at_every_size() {
    for size in SIZES {
        for part in PARTS {
            for corner in [[0, 0], [1, 0], [0, 1], [1, 1]] {
                let mut c = open(size);
                // One part at a time: the others are hidden, not in the way.
                for row in ROWS {
                    for (var, _) in row.switch {
                        c.run(&format!("{var} 0"));
                    }
                }
                c.run("cl_drawhud 1");
                // The settings of a place start like the switch of its part.
                let name = part.vars()[0].trim_end_matches("_x");
                let switch = match part {
                    Part::Fps => "cl_showfps",
                    Part::Net => "net_graph",
                    Part::Frames => "r_frametime",
                    Part::Budget => "r_budget",
                    Part::Pipeline => "r_pipeline",
                    _ => name,
                };
                c.run(&format!("{switch} 1"));
                assert!(c.hud_part(part) && row(part).is_none_or(|i| c.hud_row(i)));
                let [_, _, w, h] = rect(&c, part);
                if w > size[0] - 2. * MARGIN || h > size[1] - 2. * MARGIN {
                    continue;
                }
                let to = std::array::from_fn(|i| corner[i] as f32 * size[i]);
                let start = middle(rect(&c, part));
                if c.hud_hit(start[0], start[1]) != Hit::Part(part) {
                    continue; // under the menu at the smallest size
                }
                drag(&mut c, part, to, false);
                for other in [size, [1920., 1200.], [1280., 720.]] {
                    c.resize(other);
                    let [x, y, w, h] = rect(&c, part);
                    let want = [
                        if corner[0] == 0 {
                            MARGIN
                        } else {
                            other[0] - MARGIN - w
                        },
                        if corner[1] == 0 {
                            MARGIN
                        } else {
                            other[1] - MARGIN - h
                        },
                    ];
                    assert!(
                        near(x, want[0]) && near(y, want[1]),
                        "{part:?} {corner:?} {size:?} on {other:?}: {x} {y} for {want:?}"
                    );
                }
                assert_eq!(errors(&c), 0);
            }
        }
    }
}

#[test]
fn free_drags_follow_the_mouse_and_never_leave_the_screen() {
    for size in SIZES {
        let mut c = open(size);
        c.run("hud_strafe 0; hud_board 0; hud_boarding 0; hud_mouse 0");
        for to in [[0.31, 0.27], [0.12, 0.61], [0.4, 0.33]] {
            let to = [to[0] * size[0], to[1] * size[1]];
            drag(&mut c, Part::Speed, to, true);
            let [x, y, _, _] = rect(&c, Part::Speed);
            assert!(near(x, to[0]) && near(y, to[1]), "{size:?} {x} {y} {to:?}");
        }
        for to in [[-900., -900.], [9000., 9000.]] {
            drag(&mut c, Part::Speed, to, true);
            let [x, y, w, h] = rect(&c, Part::Speed);
            assert!(x >= -0.6 && y >= -0.6, "{x} {y}");
            assert!(x + w <= size[0] + 0.6 && y + h <= size[1] + 0.6);
        }
    }
}

#[test]
fn parts_snap_to_the_centre_and_to_each_other_but_not_with_shift() {
    let mut c = open([1920., 1200.]);
    c.run("hud_board 0; hud_strafe 0; net_graph 1; cl_showfps 1");
    let [_, _, w, _] = rect(&c, Part::Timer);
    drag(&mut c, Part::Timer, [960. - w * 0.5 + 6., 300.], false);
    assert_eq!(c.vars["hud_timer_x"].text, "0.5");
    drag(&mut c, Part::Timer, [960. - w * 0.5 + 6., 300.], true);
    assert_ne!(c.vars["hud_timer_x"].text, "0.5");
    // The FPS card on top of the net graph, one gap apart, left edges level.
    let net = rect(&c, Part::Net);
    let fps = rect(&c, Part::Fps);
    drag(
        &mut c,
        Part::Fps,
        [net[0] + 3., net[1] - fps[3] - 4.],
        false,
    );
    let fps = rect(&c, Part::Fps);
    assert_eq!([fps[0], fps[1] + fps[3] + 8.], [net[0], net[1]]);
}

#[test]
fn right_click_puts_one_back_and_escape_undoes_a_drag() {
    let mut c = open([1920., 1200.]);
    c.run("hud_strafe 0; hud_board 0; hud_keys_size 2");
    let home = rect(&c, Part::Speed);
    drag(&mut c, Part::Speed, [300., 400.], true);
    drag(&mut c, Part::Timer, [200., 700.], true);
    let timer = rect(&c, Part::Timer);
    let at = middle(rect(&c, Part::Speed));
    click(&mut c, 3, at);
    assert_eq!(rect(&c, Part::Speed), home);
    assert_eq!(rect(&c, Part::Timer), timer);
    assert_eq!(c.num("hud_keys_size"), 2.);
    // Esc in mid-drag: back where it was, and the editor stays.
    let at = middle(timer);
    mouse(&mut c, 6, 1, at, false);
    mouse(&mut c, 5, 0, [at[0] + 200., at[1] - 90.], false);
    assert_eq!(c.hud.dragged(), Some(Part::Timer));
    assert_ne!(rect(&c, Part::Timer), timer);
    c.event(&Event::sample(0, 2, "Escape"));
    assert!(c.hud.open && rect(&c, Part::Timer) == timer);
    c.event(&Event::sample(0, 2, "Escape"));
    assert!(!c.captured() && c.dirty);
}

#[test]
fn a_click_without_a_drag_changes_nothing() {
    let mut c = open([1920., 1200.]);
    c.run("r_budget 1; r_pipeline 1; net_graph 1; hud_boarding 1; cl_showfps 2; r_frametime 1");
    c.dirty = false;
    let before = values(&c);
    for part in PARTS {
        let [x, y] = middle(rect(&c, part));
        mouse(&mut c, 6, 1, [x, y], false);
        mouse(&mut c, 5, 0, [x + 1., y + 1.], false);
        mouse(&mut c, 7, 1, [x + 1., y + 1.], false);
    }
    assert_eq!(values(&c), before);
    assert!(!c.dirty);
}

#[test]
fn a_switch_remembers_what_it_turned_off() {
    let mut c = open([1920., 1200.]);
    c.run("hud_energy 0; hud_strafe 0; hud_speed_show 1");
    for (i, row) in ROWS.iter().enumerate() {
        let was = c.hud_row(i);
        let old: Vec<f32> = row.switch.iter().map(|(k, _)| c.num(k)).collect();
        c.flip_row(i);
        assert_eq!(c.hud_row(i), !was, "{}", row.name);
        c.flip_row(i);
        assert_eq!(c.hud_row(i), was, "{}", row.name);
        if was {
            let now: Vec<f32> = row.switch.iter().map(|(k, _)| c.num(k)).collect();
            assert_eq!(now, old, "{}", row.name);
        }
    }
    // Off through another setting still counts as off, and turns on.
    c.run("hud_speed 1; hud_energy 0; hud_speed_show 2");
    let speed = row(Part::Speed).unwrap();
    assert!(!c.hud_row(speed));
    c.flip_row(speed);
    assert!(c.hud_row(speed));
    assert_eq!(errors(&c), 0);
}

#[test]
fn every_option_works_with_real_clicks_and_stays_in_range() {
    for size in SIZES {
        let mut c = open(size);
        for (i, row) in ROWS.iter().enumerate() {
            if !c.hud_row(i) {
                c.flip_row(i);
            }
            c.hud.unfolded = None;
            c.hud.first = 0;
            c.show_row(i);
            let view = c.hud_view();
            let at = |c: &Console, line: Line| {
                let v = c.hud_view();
                let n = v.lines.iter().position(|l| *l == line).unwrap();
                assert!(
                    (v.first..v.first + v.shown).contains(&n),
                    "{line:?} {size:?}"
                );
                v.line(n - v.first)
            };
            assert!(view.rect[1] + view.rect[3] <= size[1] && view.rect[1] >= 0.);
            let r = at(&c, Line::Row(i));
            click(&mut c, 1, [r[0] + 120., r[1] + 10.]);
            assert_eq!(c.hud.unfolded, (!row.options.is_empty()).then_some(i));
            for (j, opt) in row.options.iter().enumerate() {
                for side in [1i8, 1, 1, -1, -1, -1, -1, -1] {
                    let r = View::control(at(&c, Line::Opt(i, j)), opt.kind, side);
                    let before = c.num(opt.var);
                    click(&mut c, 1, middle(r));
                    if !matches!(opt.kind, Kind::Step(..)) {
                        assert_ne!(c.num(opt.var), before, "{} {}", row.name, opt.name);
                    }
                }
                if let Kind::Step(low, high, ..) = opt.kind {
                    let r = at(&c, Line::Opt(i, j));
                    for (side, end) in [(-1, low), (1, high)] {
                        for _ in 0..40 {
                            click(&mut c, 1, middle(View::control(r, opt.kind, side)));
                        }
                        assert_eq!(c.num(opt.var), end, "{} {}", row.name, opt.name);
                    }
                    let old = pairs(VARS)[opt.var].clone();
                    c.run(&format!("{} {old}", opt.var));
                }
            }
        }
        assert_eq!(errors(&c), 0, "{:?}", c.lines);
    }
}

#[test]
fn reset_asks_once_and_leaves_console_only_settings() {
    let mut c = open([1920., 1200.]);
    let fresh = values(&c);
    c.run("hud_strafe_band 2; fov 110; crosshair 0; hud_crosshair 0");
    // On or off is for the console, also with "Reset all"; places are not.
    c.run("cl_showfps 2; net_graph 1; r_frametime 1; r_budget 2; r_pipeline 1");
    let kept = values(&c);
    drag(&mut c, Part::Timer, [200., 700.], false);
    for i in 0..ROWS.len() {
        c.flip_row(i);
    }
    c.run("hud_scale 2; hud_keys_x 0.2; hud_fps_x 1; hud_budget_x 0.5; hud_speed_show 0");
    let changed = values(&c);
    let button = middle(c.hud_view().reset());
    click(&mut c, 1, button);
    assert!(c.hud.sure && values(&c) == changed);
    // Any other click takes the question back.
    let title = c.hud_view().rect;
    click(&mut c, 1, [title[0] + 150., title[1] + 20.]);
    assert!(!c.hud.sure);
    let button = middle(c.hud_view().reset());
    click(&mut c, 1, button);
    click(&mut c, 1, button);
    assert_eq!(values(&c), kept);
    assert_ne!(kept, fresh);
}

#[test]
fn opens_from_the_picker_a_key_and_the_console_and_goes_back() {
    let mut c = Console::new("hudtest", false);
    c.run("bind h hud_edit; bind w +forward");
    c.event(&Event::sample(0, 2, "W"));
    assert!(c.down("+forward"));
    c.event(&Event::sample(0, 2, "H"));
    assert!(c.hud.open && !c.down("+forward"));
    // Keys and mouse belong to the editor now.
    c.event(&Event::sample(0, 2, "W"));
    assert!(!c.down("+forward"));
    c.event(&Event::sample(0, 2, "H"));
    assert!(!c.captured());
    c.picker.open = true;
    c.event(&Event::sample(0, 2, "F3"));
    assert!(c.hud.open && !c.picker.open);
    let done = middle(c.hud_view().done());
    click(&mut c, 1, done);
    assert!(c.picker.open && !c.hud.open);
    let l = c.picker.layout.hud;
    click(&mut c, 1, middle(l));
    assert!(c.hud.open);
    let mut grave = Event::sample(0, 2, "`");
    grave.key = 53;
    c.event(&grave);
    assert!(c.visible && !c.hud.open && !c.picker.open);
    c.run("hud_edit");
    assert!(c.hud.open && !c.visible);
    c.enter_level("other", false);
    assert!(!c.captured());
}

#[test]
fn the_menu_can_be_moved_and_covers_what_is_under_it() {
    let mut c = open([1280., 720.]);
    c.hud.corner = Some([400., 100.]);
    let [x, y, w, h] = c.hud_view().rect;
    mouse(&mut c, 6, 1, [x + 150., y + 20.], false);
    mouse(&mut c, 5, 0, [x + 50., y + 80.], false);
    mouse(&mut c, 7, 1, [x + 50., y + 80.], false);
    assert_eq!(c.hud_view().rect, [x - 100., y + 60., w, h]);
    // The timer under the menu cannot be grabbed through it.
    c.hud.corner = Some([480., 0.]);
    let [x, y] = middle(rect(&c, Part::Timer));
    assert!(!matches!(c.hud_hit(x, y), Hit::Part(_)));
}

#[test]
fn hiding_the_keys_leaves_the_mouse_panel_where_it_is() {
    for size in SIZES {
        let mut c = open(size);
        let before = rect(&c, Part::Mouse);
        c.run("hud_keys 0");
        assert_eq!(rect(&c, Part::Mouse), before, "{size:?}");
    }
}

#[test]
fn a_part_that_is_off_has_no_box_to_grab() {
    let mut c = open([1920., 1200.]);
    let input = row(Part::Keys).unwrap();
    assert_eq!(row(Part::Mouse), Some(input));
    let spots = [Part::Keys, Part::Mouse].map(|p| middle(rect(&c, p)));
    for (part, [x, y]) in [Part::Keys, Part::Mouse].into_iter().zip(spots) {
        assert_eq!(c.hud_hit(x, y), Hit::Part(part));
    }
    // One switch for both.
    c.flip_row(input);
    for [x, y] in spots {
        assert_eq!(c.hud_hit(x, y), Hit::None);
    }
    c.flip_row(input);
    assert!(c.on("hud_keys") && c.on("hud_mouse"));
    c.run("cl_drawhud 0");
    assert_eq!(c.hud_hit(spots[0][0], spots[0][1]), Hit::None);
}

#[test]
fn the_editor_and_the_leaderboard_replace_each_other() {
    let mut c = Console::new("hudtest", false);
    c.resize([1920., 1200.]);
    c.run("+showscores");
    assert!(c.board.open);
    c.run("hud_edit");
    assert!(c.hud.open && !c.board.open && !c.board.pinned);
    // Its key does nothing in here.
    for kind in [2, 3] {
        c.event(&Event::sample(43, kind, "Tab"));
    }
    assert!(c.hud.open && !c.board.open);
    c.run("+showscores");
    assert!(c.board.open && !c.hud.open && c.captured());
}

#[test]
fn the_diagnostic_cards_and_the_crosshair_have_no_row_but_the_cards_still_move() {
    let cards = [
        Part::Fps,
        Part::Net,
        Part::Frames,
        Part::Budget,
        Part::Pipeline,
    ];
    assert!(cards.iter().all(|&p| row(p).is_none()));
    for var in [
        "crosshair",
        "hud_crosshair",
        "showfps",
        "net_graph",
        "r_frametime",
        "r_budget",
        "r_pipelinehud",
    ] {
        assert!(pairs(VARS).contains_key(var), "{var}");
        for row in ROWS {
            assert!(row.switch.iter().all(|(v, _)| *v != var), "{var}");
            assert!(row.options.iter().all(|o| o.var != var), "{var}");
        }
    }
    let mut c = open([1920., 1200.]);
    c.run("cl_showfps 1");
    drag(&mut c, Part::Fps, [700., 500.], true);
    let [x, y, _, _] = rect(&c, Part::Fps);
    assert!(near(x, 700.) && near(y, 500.), "{x} {y}");
}
