// SPDX-License-Identifier: GPL-2.0-or-later
//! Frame panels share a 100 ms sampler. Local ticks update independently,
//! reusing the completed history columns between simulation steps.
use super::*;
use crate::telemetry::{COLS, STAGES, Telemetry};

#[derive(Default)]
pub(super) struct Panels {
    frames: Cached<(u64, u64, f32, f32)>,
    rates: Cached<(u64, u8, f32, f32, [f32; 2])>,
    past: Cached<(u64, f32, f32, f32)>,
    scratch: String,
}
const GREEN: Colour = [0.47, 0.94, 0.70, 1.];
pub(super) const RED: Colour = [1., 0.43, 0.39, 1.];
const TRACK: Colour = [0.20, 0.27, 0.34, 0.78];
const X: f32 = HUD_MARGIN;
pub(super) const FRAME_HEIGHT: f32 = 168.;
pub(super) fn graph_height(mode: u8) -> f32 {
    match mode {
        0 => 0.,
        1 => 70.,
        2 => 160.,
        _ => 185.,
    }
}
pub(super) fn budget_height(mode: u8) -> f32 {
    match mode {
        1 => 236.,
        2 => 356.,
        _ => 406.,
    }
}
pub(super) fn pipeline_height(mode: u8) -> f32 {
    if mode == 2 { 219. } else { 130. }
}
const PAD: f32 = HUD_PAD;
const WIDTH: f32 = COLS as f32 * 4.;
pub(super) const W: f32 = WIDTH + PAD * 2.;
const LEFT: f32 = X + PAD;
const RIGHT: f32 = LEFT + WIDTH;
const COLUMN: f32 = 208.;

// Work::stages order, bottom to top in the budget history.
const PARTS: [(&str, Colour); STAGES] = [
    ("Input", ICE),
    ("Simulation", GREEN),
    ("UI", [0.82, 0.65, 1., 1.]),
    ("Scene", [0.96, 0.58, 0.35, 1.]),
    ("Screen wait", RED),
    ("Upload", [0.26, 0.81, 0.85, 1.]),
    ("Draw list", GOLD),
    ("Submit", [0.98, 0.52, 0.78, 1.]),
    ("Other", DIM),
    ("FPS cap", [0.36, 0.46, 0.61, 1.]),
];

impl Ui {
    pub(super) fn diagnostics(&mut self, t: &Telemetry, c: &Console) {
        let mut place = self.place(c);
        place.mode = t.mode;
        if t.mode.frame_metrics() {
            self.cached(
                |ui| &mut ui.panels.frames,
                (
                    t.revision,
                    c.hud_revision,
                    self.next_panel_y,
                    self.hud_bg_alpha,
                ),
                |ui| {
                    if t.mode.budget != 0 {
                        let [x, y] = place.spot(Part::Budget).at;
                        ui.shifted(x, |ui| ui.budget(t, y));
                    }
                    if t.mode.pipeline != 0 {
                        let [x, y] = place.spot(Part::Pipeline).at;
                        ui.shifted(x, |ui| ui.pipeline(t, y));
                    }
                    if t.mode.times {
                        ui.frames(t, place.spot(Part::Frames).at);
                    }
                },
            );
        }
        if t.mode.graph != 0 {
            let scale = c.num("host_timescale");
            let at = place.spot(Part::Net).at;
            self.cached(
                |ui| &mut ui.panels.rates,
                (t.graph.revision, t.mode.graph, scale, self.hud_bg_alpha, at),
                |ui| ui.shifted(at[0], |ui| ui.rates(t, scale, at[1])),
            );
        }
    }
    /// These cards are laid out for the left margin; put one somewhere else.
    fn shifted(&mut self, x: f32, draw: impl FnOnce(&mut Self)) {
        let first = self.verts.len();
        draw(self);
        if x != X {
            for q in &mut self.verts[first..] {
                q[0] += x - X;
            }
        }
    }
    fn right(&mut self, edge: f32, y: f32, col: Colour, text: &str) {
        self.align_right(edge, y, 15., col, text);
    }
    pub(super) fn panel(&mut self, [x, y, w, h]: [f32; 4], title: &str, tag: &str) {
        self.card(x, y, w, h);
        self.rect(x + PAD, y + 12., 3., 15., 1., ICE);
        self.label(x + PAD + 11., y + 26., 17., INK, title);
        self.right(x + w - PAD, y + 25., ICE, tag);
    }
    fn part(&mut self, x: f32, y: f32, i: usize) {
        let (name, colour) = PARTS[i];
        self.rect(x, y - 10., 9., 9., 2., colour);
        self.label(x + 16., y, 15., INK, name);
    }
    fn budget(&mut self, t: &Telemetry, y: f32) {
        let s = &t.snapshot;
        let mode = t.mode.budget;
        let h = budget_height(mode);
        let total = s.mean.iter().sum::<f32>();
        let cap = s.fields[0];
        let tag = if cap >= 1. {
            format!("{total:.2} ms    {cap:.0} FPS cap")
        } else {
            format!("{total:.2} ms    Uncapped")
        };
        self.panel([X, y, W, h], "FRAME BUDGET", &tag);
        let target = if cap >= 1. { 1000. / cap } else { 0. };
        let top = s.worst.max(target).max(0.001) * 1.06;
        let base = y + 116.;
        self.grid(X, y + 36., 80.);
        for (i, b) in t.history().enumerate() {
            let mut sum = 0.;
            let mut bottom = base;
            for (v, (_, colour)) in b.stages.into_iter().zip(PARTS) {
                sum += v;
                // Round boundaries, not individual heights, to avoid
                // introducing gaps or padding the total for tiny stages.
                let edge = base - (80. * (sum / top).min(1.)).round();
                if edge < bottom {
                    self.rect(LEFT + 4. * i as f32, edge, 4., bottom - edge, 0., colour);
                    bottom = edge;
                }
            }
        }
        if target > 0. {
            self.rect(
                LEFT,
                base - (80. * target / top).round(),
                WIDTH,
                1.,
                0.,
                INK,
            );
        }
        if mode == 1 {
            for (i, v) in s.mean.iter().enumerate() {
                let x = LEFT + (i / 5) as f32 * COLUMN;
                let row = y + 139. + (i % 5) as f32 * 20.;
                self.part(x, row, i);
                self.right(x + WIDTH - COLUMN, row, INK, &format!("{v:.2} ms"));
            }
        } else {
            for (edge, label) in [
                (RIGHT - 170., "Avg ms"),
                (RIGHT - 70., "Peak ms"),
                (RIGHT, "%"),
            ] {
                self.right(edge, y + 139., DIM, label);
            }
            for (i, v) in s.mean.iter().enumerate() {
                let row = y + 159. + i as f32 * 20.;
                self.part(LEFT, row, i);
                self.right(RIGHT - 170., row, INK, &format!("{v:.3}"));
                self.right(RIGHT - 70., row, INK, &format!("{:.3}", s.peak[i]));
                self.right(
                    RIGHT,
                    row,
                    DIM,
                    &format!("{:.1}", v * 100. / total.max(0.001)),
                );
            }
        }
        if mode == 3 {
            let l = s.last;
            self.rect(LEFT, y + 349., WIDTH, 1., 0., TRACK);
            self.label(
                LEFT,
                y + 368.,
                15.,
                INK,
                &format!("Scene  {} draws", l.draws),
            );
            self.right(RIGHT, y + 368., DIM, &format!("{} tris", l.triangles));
            self.label(
                LEFT,
                y + 389.,
                15.,
                INK,
                &format!("UI     {} quads", l.quads),
            );
            self.right(
                RIGHT,
                y + 389.,
                DIM,
                &format!(
                    "{:.1} KiB   {:.1} us",
                    l.quads as f32 / 16.,
                    s.driver_ui * 1000.
                ),
            );
        }
    }
    fn pipeline(&mut self, t: &Telemetry, y: f32) {
        let s = &t.snapshot;
        let plot = t.mode.pipeline == 2;
        let tag = if s.fields[1] > 0. {
            "CPU ms   VSync on"
        } else {
            "CPU ms   VSync off"
        };
        self.panel([X, y, W, pipeline_height(t.mode.pipeline)], "RENDER", tag);
        for i in 0..4 {
            let x = LEFT + (i / 2) as f32 * COLUMN;
            let row = y + 49. + (i % 2) as f32 * 21.;
            self.part(x, row, i + 4);
            self.right(
                x + WIDTH - COLUMN,
                row,
                INK,
                &format!("{:.3}", s.mean[i + 4]),
            );
        }
        self.label(
            LEFT,
            y + 92.,
            15.,
            DIM,
            &format!("{} passes", s.last.driver.passes),
        );
        self.right(
            RIGHT,
            y + 92.,
            DIM,
            &format!("{:.1} KiB indices", s.last.index_bytes as f32 / 1024.),
        );
        let plus = if s.pending >= 4 { "+" } else { "" };
        self.label(
            LEFT,
            y + 113.,
            15.,
            INK,
            &format!("GPU queue peak {}{plus}", s.pending),
        );
        self.right(RIGHT, y + 113., INK, &format!("Oldest {:.2} ms", s.oldest));
        if plot {
            self.grid(X, y + 125., 54.);
            for (i, b) in t.history().enumerate() {
                self.bars(
                    y + 125.,
                    54.,
                    i,
                    [(b.screen_wait() / 4., RED), (b.queue as f32 / 4., GOLD)],
                );
            }
            self.label(LEFT, y + 202., 15., RED, "Screen wait 0-4 ms");
            self.right(RIGHT, y + 202., GOLD, "Queued 0-4");
        }
    }
    fn frames(&mut self, t: &Telemetry, [x, y]: [f32; 2]) {
        let s = &t.snapshot;
        let top = [1., 2., 4., 8., 16., 33., 67., 125., 250.]
            .into_iter()
            .find(|&v| v >= s.frame * 1.8)
            .unwrap_or(500.);
        let tag = if s.frame > 0. {
            format!("10s  0-{top:.0}ms  Worst {:.2}ms", s.worst)
        } else {
            "10 s".into()
        };
        self.panel([x, y, W, FRAME_HEIGHT], "FRAME TIME", &tag);
        self.grid(x, y + 36., 66.);
        for (i, b) in t.history().enumerate() {
            if b.peak == 0. {
                continue;
            }
            let col = if b.peak > 2. * s.frame {
                RED
            } else if b.peak > 1.4 * s.frame {
                GOLD
            } else {
                GREEN
            };
            let h = (66. * (b.peak / top).min(1.)).round().max(1.);
            self.rect(x + PAD + 4. * i as f32, y + 102. - h, 3., h, 0., col);
        }
        let fps = if s.frame > 0. { 1000. / s.frame } else { 0. };
        for (i, (label, v)) in [
            ("Avg", fps),
            ("Mean", s.frame),
            ("1% low", s.low1),
            ("0.1% low", s.low01),
        ]
        .into_iter()
        .enumerate()
        {
            let xx = x + PAD + (i / 2) as f32 * COLUMN;
            let row = y + 126. + (i % 2) as f32 * 23.;
            self.label(xx, row, 15., DIM, label);
            let text = if s.frame == 0. {
                "--".into()
            } else if i == 1 {
                format!("{v:.2} ms")
            } else {
                format!("{v:.0} FPS")
            };
            self.right(
                xx + WIDTH - COLUMN,
                row,
                if i < 2 { INK } else { GOLD },
                &text,
            );
        }
    }
    fn rates(&mut self, t: &Telemetry, scale: f32, y: f32) {
        use std::fmt::Write;
        let mut text = std::mem::take(&mut self.panels.scratch);
        let s = &t.graph;
        let mode = t.mode.graph;
        let h = graph_height(mode);
        text.clear();
        write!(
            text,
            "{} ms   {:.2} Hz   x{scale:.2}",
            s.step.as_millis(),
            1. / s.step.as_secs_f32()
        )
        .unwrap();
        self.panel([X, y, W, h], "LOCAL TICKS", &text);
        for (i, (label, rate, colour)) in [("IN", s.in_hz, ICE), ("OUT", s.out_hz, GOLD)]
            .into_iter()
            .enumerate()
        {
            let x = LEFT + i as f32 * COLUMN;
            self.label(x, y + 51., 16., colour, label);
            text.clear();
            write!(text, "{rate:.1}/s").unwrap();
            self.right(x + WIDTH - COLUMN, y + 51., colour, &text);
        }
        if mode >= 2 {
            let span = (scale * 10.).ceil().max(10.);
            let values = |commands: u32, states: u32| {
                [(states as f32 / span, ICE), (commands as f32 / span, GOLD)]
            };
            let chart_y = y + 62.;
            self.cached(
                |ui| &mut ui.panels.past,
                (s.columns, span, y, self.hud_bg_alpha),
                |ui| {
                    ui.grid(X, chart_y, 58.);
                    for (i, b) in s.history().take(COLS - 1).enumerate() {
                        ui.bars(chart_y, 58., i, values(b.commands, b.states));
                    }
                    ui.label(
                        LEFT,
                        y + 142.,
                        15.,
                        DIM,
                        &format!("0-{span:.0} ticks / 100 ms"),
                    );
                    ui.right(RIGHT, y + 142., DIM, "10 s");
                },
            );
            let b = s.current();
            self.bars(chart_y, 58., COLS - 1, values(b.commands, b.states));
        }
        if mode == 3 {
            text.clear();
            write!(text, "Peak {}/frame  Phase {:.2} ms", s.peak, s.phase_ms).unwrap();
            self.label(LEFT, y + 167., 15., INK, &text);
            text.clear();
            write!(text, "Cut {:.1} ms", s.cut_ms).unwrap();
            self.right(
                RIGHT,
                y + 167.,
                if s.cut_ms > 0. { RED } else { DIM },
                &text,
            );
        }
        self.panels.scratch = text;
    }
    fn grid(&mut self, x: f32, y: f32, h: f32) {
        let x = x + PAD;
        self.rect(x, y, WIDTH, h, 2., [0., 0., 0., 0.53 * self.hud_bg_alpha]);
        self.rect(x, y + h * 0.5, WIDTH, 1., 0., TRACK);
        for i in 1..10 {
            self.rect(x + 40. * i as f32, y, 1., h, 0., TRACK);
        }
    }
    fn bars(&mut self, y: f32, h: f32, i: usize, series: [(f32, Colour); 2]) {
        for (j, (v, c)) in series.into_iter().enumerate() {
            if v <= 0. {
                continue;
            }
            let height = (h * v.min(1.)).round().max(1.);
            self.rect(
                LEFT + (4 * i + 2 * j) as f32,
                y + h - height,
                2.,
                height,
                0.,
                c,
            );
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{
        telemetry::{Driver, Mode, Work},
        video::GLYPHS,
    };

    pub(in crate::ui) fn preview() -> Ui {
        Ui::new(vec![
            Glyph {
                w: 8.,
                h: 14.,
                y: -11.,
                ..Default::default()
            };
            GLYPHS
        ])
    }

    #[test]
    fn top_panels_follow_visible_rows_without_waiting_for_a_sample() {
        let mut ui = preview();
        let mut t = Telemetry::default();
        t.configure(Mode {
            budget: 3,
            pipeline: 2,
            graph: 3,
            times: true,
        });
        let mut c = Console::new("", false);
        let g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        let scene = Scene::menu();
        for (cmd, fps, rows) in [
            ("cl_showfps 0", false, 0.),
            ("cl_showfps 1", true, 0.),
            ("cl_showfps 2;cl_showpos 1;r_speeds 1", true, 2.),
            ("cl_showfps 0;cl_showpos 0", false, 1.),
            ("cl_drawhud 0", false, 0.),
        ] {
            c.run(cmd);
            ui.draw(&c, &g, &scene, 180., 0., true);
            ui.foreground(&c, &g, 0., &t);
            let counter = ui.verts.iter().find(|q| q[12] == 1. && q[3] == FPS_HEIGHT);
            assert_eq!(counter.map(|q| [q[0], q[1]]), fps.then_some([X, X]));
            let panel = |h| ui.verts.iter().find(|q| q[2] == W && q[3] == h).unwrap();
            let y = X + if fps { FPS_HEIGHT + HUD_GAP } else { 0. } + 22. * rows;
            assert_eq!(panel(406.)[..2], [X, y]);
            assert_eq!(panel(219.)[..2], [X, y + 406. + HUD_GAP]);
            assert_eq!(panel(FRAME_HEIGHT)[..2], [1920. - W - X, X]);
        }
    }

    #[test]
    fn timer_is_level_with_the_other_cards_at_every_size() {
        let mut ui = preview();
        let mut c = Console::new("", false);
        let course = crate::course::display_tests::fixture();
        for (size, y, top) in [
            ([1920., 1200.], "0", X),
            ([2560., 1440.], "0", X),
            ([720., 480.], "0", X),
            ([1920., 1200.], "0.25", 300.),
        ] {
            ui.resize(size);
            c.run(&format!("hud_timer_y {y}"));
            ui.verts.clear();
            ui.hud_bg_alpha = c.num("hud_bg_alpha");
            ui.timer(&c, &course);
            ui.card(X, X, W, FRAME_HEIGHT);
            let timer = ui.verts[0];
            let other = *ui.verts.last().unwrap();
            assert_eq!(timer[1], top);
            assert_eq!((timer[0] + timer[2] * 0.5).round(), size[0] * 0.5);
            // Same colour, opacity and corners.
            assert_eq!((&timer[4..8], &timer[12..]), (&other[4..8], &other[12..]));
        }
    }

    #[test]
    fn split_is_below_the_timer_or_above_it_at_the_bottom() {
        use crate::course::display_tests::{fixture, step};
        let mut course = fixture();
        for (a, b) in [(0., 0.), (0., 100.), (100., 120.), (120., 200.)] {
            step(&mut course, a, b);
        }
        assert!(course.display(4.).split_ms.is_some());
        let mut ui = preview();
        let mut c = Console::new("", false);
        for size in [[1920., 1200.], [720., 480.]] {
            ui.resize(size);
            for (y, above) in [("0", false), ("0.5", false), ("1", true)] {
                c.run(&format!("hud_timer_y {y}"));
                ui.verts.clear();
                ui.hud_bg_alpha = c.num("hud_bg_alpha");
                ui.timer(&c, &course);
                let cards: Vec<_> = ui.verts.iter().filter(|q| q[13] == CARD).collect();
                let [timer, split] = cards[..] else {
                    panic!("{} cards", cards.len())
                };
                assert_eq!((split[0], split[2]), (timer[0], timer[2]));
                if above {
                    assert_eq!(timer[1] + timer[3], size[1] - X);
                    assert_eq!(split[1] + split[3] + HUD_GAP, timer[1]);
                } else {
                    assert_eq!(timer[1] + timer[3] + HUD_GAP, split[1]);
                }
            }
        }
    }

    #[test]
    fn net_graph_shows_in_then_out_in_both_labels_and_bars() {
        use crate::{input::Frame, telemetry::STEP};
        let mut ui = preview();
        for (i, glyph) in ui.glyphs.iter_mut().enumerate() {
            glyph.u = (i % 96) as f32;
            glyph.advance = 8.;
        }
        let mut t = Telemetry::default();
        t.configure(Mode {
            graph: 2,
            ..Mode::default()
        });
        for _ in 0..2 {
            t.moved(
                &Frame {
                    ticks: 3,
                    states: 1,
                    elapsed: std::time::Duration::from_millis(100),
                    ..Default::default()
                },
                STEP,
            );
        }
        ui.rates(&t, 1., 1200. - X - graph_height(t.mode.graph));
        let y = ui.verts[0][1] + 51.;
        let line: String = ui
            .verts
            .iter()
            .filter(|q| q[12] == 0. && q[1] == y - 11.)
            .map(|q| char::from(32 + (q[8] * crate::video::ATLAS_W as f32) as u8))
            .collect();
        assert_eq!(line, "IN10.0/sOUT30.0/s");
        for col in [COLS - 2, COLS - 1] {
            let bar = |offset| {
                ui.verts
                    .iter()
                    .find(|q| q[0] == LEFT + 4. * col as f32 + offset && q[2] == 2.)
                    .unwrap()
            };
            assert_eq!(bar(0.)[4..8], ICE);
            assert_eq!(bar(2.)[4..8], GOLD);
            assert_eq!((bar(0.)[3], bar(2.)[3]), (6., 17.));
        }
    }

    #[test]
    fn tick_modes_keep_text_inside_bottom_padding() {
        let mut ui = preview();
        let mut t = Telemetry::default();
        for graph in 1..=3 {
            t.configure(Mode {
                graph,
                ..Mode::default()
            });
            ui.verts.clear();
            ui.rates(&t, 1., 1200. - X - graph_height(t.mode.graph));
            let panel = ui.verts[0];
            let bottom = panel[1] + panel[3];
            assert_eq!(bottom, 1184.);
            let last = ui
                .verts
                .iter()
                .filter(|q| q[12] == 0.)
                .map(|q| q[1] + q[3])
                .reduce(f32::max)
                .unwrap();
            assert!((14.0..=18.0).contains(&(bottom - last)));
        }
    }

    #[test]
    fn all_budget_modes_stack_the_same_stages_in_one_column() {
        let mut ui = preview();
        let mut t = Telemetry::default();
        let work = Work {
            input: 1.,
            sim: 1.,
            ui: 1.,
            render: 5.,
            sleep: 1.,
            driver: Driver {
                acquire: 1_000_000,
                upload: 1_000_000,
                encode: 1_000_000,
                submit: 1_000_000,
                ..Driver::default()
            },
            ..Work::default()
        };
        for budget in 1..=3 {
            t.configure(Mode {
                budget,
                ..Mode::default()
            });
            if budget == 1 {
                t.submit(work, None, [100., 0.]);
                t.submit(work, Some(10.), [100., 0.]);
            }
            ui.verts.clear();
            ui.budget(&t, 124.);
            let mut column = ui.verts.iter().filter(|q| q[0] == RIGHT - 4. && q[2] == 4.);
            let mut bottom = None;
            for (_, colour) in PARTS {
                let rect = column.next().unwrap();
                assert_eq!(&rect[4..8], &colour);
                if let Some(edge) = bottom {
                    assert_eq!(rect[1] + rect[3], edge);
                }
                bottom = Some(rect[1]);
            }
            assert!(column.next().is_none());
        }
    }
}
