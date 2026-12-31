// SPDX-License-Identifier: GPL-2.0-or-later
//! The two ways to hold a frame back, against a simulated card and screen.
use super::*;

struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as f64 / (1u64 << 31) as f64
    }
    fn about(&mut self, value: f64, part: f64) -> f64 {
        value * (1. + part * (self.roll() * 2. - 1.))
    }
}

/// A card that works on one frame at a time while one more may wait. Returns
/// the frames per second and the mean time from controls to picture.
fn card(hold: bool, game: impl Fn(usize) -> f64, card: impl Fn(usize) -> f64) -> (f64, f64) {
    let (mut dice, mut method) = (Dice(1), Card::default());
    let (mut now, mut done, mut delay) = (0f64, [0f64; 2], 0.);
    let frames = 20_000;
    for i in 0..frames {
        let waited = (done[0] - now).max(0.);
        now = now.max(done[0]);
        if hold {
            now += method.next(waited);
        }
        let read = now;
        now += dice.about(game(i), 0.05);
        let end = now.max(done[1]) + dice.about(card(i), 0.05);
        done = [done[1], end];
        delay += end - read;
    }
    (frames as f64 * 1000. / done[1], delay / frames as f64)
}

#[test]
fn frames_are_held_back_without_costing_any() {
    for (game, busy, least) in [(0.15, 0.6, 0.65), (0.3, 4., 0.65), (0.3, 16., 0.65)] {
        let before = card(false, |_| game, |_| busy);
        let after = card(true, |_| game, |_| busy);
        assert!(after.0 > before.0 * 0.995, "{before:?} {after:?}");
        assert!(after.1 < before.1 * 0.72, "{before:?} {after:?}");
        // Never below what one frame takes.
        assert!(after.1 > (game + busy) * 0.95 && before.1 * least < after.1 * 1.2);
    }
}
#[test]
fn a_game_slower_than_the_card_is_left_alone() {
    let before = card(false, |_| 0.5, |_| 0.2);
    let after = card(true, |_| 0.5, |_| 0.2);
    assert!(after.0 > before.0 * 0.995 && (after.1 - before.1).abs() < 0.01);
}
#[test]
fn sudden_changes_of_load_cost_next_to_nothing() {
    let load = |i: usize| if i / 300 % 2 == 0 { 1.2 } else { 0.4 };
    let before = card(false, |_| 0.15, load);
    let after = card(true, |_| 0.15, load);
    assert!(after.0 > before.0 * 0.99, "{before:?} {after:?}");
    assert!(after.1 < before.1 * 0.75, "{before:?} {after:?}");
}

/// A screen with a fixed refresh that takes only frames finished `lead`
/// before it. Returns the mean time from controls to screen in the second half
/// and the missed refreshes of both halves.
fn screen(hold: bool, hz: f64, lead: f64, busy: f64, stutter: bool) -> (f64, [usize; 2]) {
    let (mut dice, mut method) = (Dice(1), Refresh::default());
    let beat = 1000. / hz;
    let (mut shown, mut wait, mut delay) = (0f64, 0., 0.);
    let mut missed = [0; 2];
    let frames = (120. * hz) as usize;
    for i in 0..frames {
        let read = shown + wait;
        let mut work = dice.about(0.2 + busy, 0.1);
        if stutter && dice.roll() < 0.0005 {
            work += 1. + 5. * dice.roll();
        }
        let done = read + work;
        let next = (((done + lead) / beat).floor() + 1.) * beat;
        let half = usize::from(i >= frames / 2);
        missed[half] += usize::from(next - shown > beat * 1.5);
        delay += (next - read) * half as f64;
        if hold {
            wait = method.next(next - shown, done - read, next - done);
        }
        shown = next;
    }
    (delay * 2. / frames as f64, missed)
}

#[test]
fn a_frame_is_ready_just_before_its_refresh() {
    for hz in [60., 144., 300.] {
        for lead in [0., 0.8] {
            let (before, _) = screen(false, hz, lead, 0.5, false);
            let (after, missed) = screen(true, hz, lead, 0.5, false);
            assert!((before - 1000. / hz).abs() < 0.01, "{hz} {lead} {before}");
            // The frame itself, the lead, the margin, and what was learnt.
            let most = 0.7 + lead + 100. / hz + 0.4;
            assert!(after < most * 1.6, "{hz} {lead} {after} {most}");
            assert!(missed[0] <= 8 && missed[1] <= 2, "{hz} {lead} {missed:?}");
        }
    }
}
#[test]
fn stutters_do_not_use_up_the_gain() {
    let (_, usual) = screen(false, 300., 0., 0.5, true);
    let (after, missed) = screen(true, 300., 0., 0.5, true);
    assert!(after < 2., "{after}");
    assert!(missed[1] < usual[1] + 15, "{usual:?} {missed:?}");
}
#[test]
fn a_card_that_barely_makes_it_is_not_held_back() {
    let (before, usual) = screen(false, 144., 0.5, 5.5, false);
    let (after, missed) = screen(true, 144., 0.5, 5.5, false);
    assert!(after <= before + 0.01, "{before} {after}");
    assert!(missed[1] <= usual[1] + 3, "{usual:?} {missed:?}");
}
#[test]
fn another_refresh_rate_is_learnt() {
    let mut method = Refresh::default();
    for _ in 0..3000 {
        method.next(1000. / 300., 0.6, 2.);
    }
    assert!((method.beat - 1000. / 300.).abs() < 0.02);
    for _ in 0..1000 {
        method.next(1000. / 60., 0.6, 2.);
    }
    assert!((method.beat - 1000. / 60.).abs() < 0.1, "{}", method.beat);
}

#[test]
fn beats_do_not_drift_and_never_rush() {
    let (mut beat, start) = (Beat::default(), Instant::now());
    let period = Duration::from_micros(3333);
    assert_eq!(beat.next(start, period), Some(start));
    // Late by a different time each frame, but never by a whole one.
    for i in 1..1000u32 {
        let now = start + period * i + Duration::from_micros(u64::from(i * 7 % 3000));
        assert_eq!(beat.next(now, period), Some(start + period * i));
    }
    // A long stop: from now on, one frame per period again.
    let late = start + period * 1200;
    assert_eq!(beat.next(late, period), Some(late));
    assert_eq!(beat.next(late, period), Some(late + period));
    assert_eq!(beat.next(late, Duration::ZERO), None);
    assert_eq!(beat.next(late, period), Some(late));
}
#[test]
fn waking_up_is_never_early_and_learns() {
    let mut sleeper = Sleeper::default();
    for _ in 0..50 {
        let due = Instant::now() + Duration::from_micros(700);
        sleeper.until(due);
        assert!(Instant::now() >= due);
    }
    sleeper.learn(Duration::from_millis(9));
    assert_eq!(sleeper.late, Sleeper::MOST);
    for _ in 0..400 {
        sleeper.learn(Duration::ZERO);
    }
    assert!(sleeper.late < Duration::from_micros(10));
}

#[test]
fn one_late_wake_up_does_not_keep_it_awake() {
    // Longer than the whole wait, as after a hiccup of the system.
    let mut sleeper = Sleeper {
        late: Duration::from_millis(1),
    };
    let sleeps_again = (0..500).any(|_| {
        sleeper.until(Instant::now() + Duration::from_micros(300));
        sleeper.late < Duration::from_micros(250)
    });
    assert!(sleeps_again, "still {:?}", sleeper.late);
}
