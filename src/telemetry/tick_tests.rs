// SPDX-License-Identifier: GPL-2.0-or-later
//! Independent telemetry checks: no renderer, wall clock, map, or actual SDL
//! input required. Echoing the configured rate instead of counting must fail.
use super::{Duration, Frame, Mode, STEP, Telemetry, Work};

fn enable(t: &mut Telemetry, graph: u8) {
    t.configure(Mode {
        graph,
        ..Mode::default()
    });
}
fn update(t: &mut Telemetry, ms: u64, commands: u32, states: u32, step_ms: u64) {
    let frame = Frame {
        ticks: commands,
        states,
        elapsed: Duration::from_millis(ms),
        cut: Duration::from_millis(ms.saturating_sub(250)),
        ..Frame::default()
    };
    t.moved(&frame, Duration::from_millis(step_ms));
}
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.001, "{a} vs {b}");
}

#[test]
fn observed_cadence_is_not_the_target_or_the_presentation_rate() {
    for step_ms in [10, 15] {
        let mut t = Telemetry::default();
        enable(&mut t, 3);
        let initial = t.graph.revision;
        // Ten full 100ms intervals; rendering can drop or double submit.
        for i in 0..10 {
            let before = t.graph.revision;
            for _ in 0..16 {
                update(&mut t, 5, 0, 0, step_ms);
            }
            assert_eq!(t.graph.revision, before);
            update(&mut t, 20, 5, 3, step_ms);
            if i % 3 == 0 {
                for _ in 0..2 {
                    t.submit(Work::default(), Some(1.0), [0.; 2]);
                }
            }
        }
        assert_eq!(t.graph.revision, initial + 10);
        near(t.graph.out_hz, 50.);
        near(t.graph.in_hz, 30.);
        assert_eq!(t.graph.step, Duration::from_millis(step_ms));
        assert_eq!(
            (t.totals.ticks_out, t.totals.ticks_in, t.graph.peak),
            (50, 30, 3)
        );
        let nonempty: Vec<_> = t
            .graph
            .history()
            .filter(|b| b.commands != 0)
            .map(|b| (b.commands, b.states))
            .collect();
        assert_eq!(nonempty, vec![(5, 3); 10]);
    }
}

#[test]
fn zero_tick_stall_preserves_only_the_actual_input_clamp() {
    use crate::{console::Console, input::Input, play::Game};
    let mut c = Console::new("tickcheck", false);
    let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
    c.run("host_timescale 0.01");
    let mut t = Telemetry::default();
    enable(&mut t, 3);
    let mut scheduler = Input::new(0);
    let before = t.graph.revision;
    // 600 ms stall leaves 250 ms usable. Five more 250 ms frames give
    // exactly one 15ms simulation tick at 1% time, after 1.850s wall time.
    for at in [600_u64, 850, 1100, 1350, 1600, 1850] {
        let frame = scheduler.frame(at * 1_000_000, &mut c, &mut g, false, |g, c| {
            g.tick(c);
            true
        });
        t.moved(&frame, STEP);
        assert_eq!(frame.elapsed.as_millis(), if at == 600 { 600 } else { 250 });
        assert_eq!(frame.cut.as_millis(), if at == 600 { 350 } else { 0 });
        if at < 1850 {
            assert_eq!(t.graph.revision, before);
        }
    }
    assert_eq!(t.graph.revision, before + 1);
    near(t.graph.out_hz, 1. / 1.85);
    near(t.graph.in_hz, 1. / 1.85);
    near(t.graph.cut_ms, 350.);
    near(t.graph.phase_ms, 0.);
    for _ in 0..10 {
        update(&mut t, 100, 3, 2, 15);
    }
    near(t.graph.cut_ms, 0.);
    near(t.graph.in_hz, 20.);
    near(t.graph.out_hz, 30.);
}

#[test]
fn graph_reset_invalidates_both_caches_without_losing_run_totals() {
    let mut t = Telemetry::default();
    enable(&mut t, 3);
    update(&mut t, 500, 17, 16, 15);
    update(&mut t, 400, 0, 0, 15);
    assert_eq!(t.graph.peak, 16);
    near(t.graph.cut_ms, 250.);
    let active = (t.graph.revision, t.graph.columns);
    enable(&mut t, 2);
    assert_eq!((t.graph.revision, t.graph.columns), active);
    enable(&mut t, 0);
    update(&mut t, 120, 9, 7, 15);
    enable(&mut t, 3);
    assert!(t.graph.revision > active.0 && t.graph.columns > active.1);
    assert!(t.graph.history().all(|b| b.states == 0 && b.commands == 0));
    assert_eq!(t.graph.peak, 0);
    near(t.graph.cut_ms, 0.);
    update(&mut t, 20, 2, 1, 10);
    near(t.graph.out_hz, 100.);
    near(t.graph.in_hz, 50.);
    near(t.graph.cut_ms, 0.);
    assert_eq!((t.totals.ticks_out, t.totals.ticks_in), (28, 24));
    // A stall longer than the chart horizon cannot resurrect stale columns.
    update(&mut t, 12_000, 16, 16, 15);
    assert_eq!(t.graph.history().map(|c| c.commands).sum::<u32>(), 16);
    near(t.graph.out_hz, 16. / 12.);
    near(t.graph.cut_ms, 11_750.);
}
