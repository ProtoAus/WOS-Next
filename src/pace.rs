// SPDX-License-Identifier: GPL-2.0-or-later
//! When the next frame starts. The controls are read right after this wait, so
//! whatever a frame would otherwise spend in a queue behind other frames is
//! spent here instead: first until the graphics card or the screen can nearly
//! use the frame, then until the next beat of the frame cap.
use crate::video::Video;
use std::time::{Duration, Instant};

/// Beats at a fixed distance. A late frame doesn't move the ones after it.
#[derive(Default)]
struct Beat {
    due: Option<Instant>,
}
impl Beat {
    fn next(&mut self, now: Instant, period: Duration) -> Option<Instant> {
        if period.is_zero() {
            self.due = None;
            return None;
        }
        // A whole beat behind: start over, never catch up in a rush.
        let due = self.due.map(|due| due + period);
        self.due = Some(due.filter(|&due| due + period > now).unwrap_or(now));
        self.due
    }
}

/// Sleeps most of the time and stays awake for the rest: a sleep alone ends
/// whenever the system gets around to it. How long the rest is follows how
/// late the sleeps really end here.
struct Sleeper {
    late: Duration,
}
impl Default for Sleeper {
    fn default() -> Self {
        Self {
            late: Duration::from_micros(100),
        }
    }
}
impl Sleeper {
    const LEAST: Duration = Duration::from_micros(20);
    const MOST: Duration = Duration::from_micros(1500);
    /// Not worth a sleep.
    const SHORT: Duration = Duration::from_micros(100);
    fn until(&mut self, due: Instant) {
        let start = Instant::now();
        let left = due.saturating_duration_since(start);
        let nap = left.saturating_sub(self.late + Self::LEAST);
        if !nap.is_zero() {
            std::thread::sleep(nap);
            self.learn(start.elapsed().saturating_sub(nap));
        } else if left > Self::SHORT {
            // Awake for all of it. If that is only because of one late sleep,
            // the next waits have to try again.
            self.learn(Duration::ZERO);
        }
        while Instant::now() < due {
            std::hint::spin_loop();
        }
    }
    fn learn(&mut self, late: Duration) {
        // Up at once, down slowly.
        self.late = late.max(self.late - self.late / 64).min(Self::MOST);
    }
}

/// Without vsync: how long to hold a frame back once the card has taken the one
/// before. The finished frame should arrive just before the card runs out of
/// work, no earlier. All times in milliseconds.
#[derive(Default)]
struct Card {
    hold: f64,
}
impl Card {
    /// How long the card should still be busy when a frame arrives.
    const SPARE: f64 = 0.06;
    /// `waited`: how long the card kept the game waiting this time.
    fn next(&mut self, waited: f64) -> f64 {
        self.hold = if waited < Self::SPARE / 2. {
            // The card may have run dry. Give way quickly.
            (self.hold * 0.75 - 0.005).max(0.)
        } else {
            self.hold + (waited - Self::SPARE).max(0.) / 8.
        };
        self.hold
    }
}

/// With vsync: how long to hold a frame back once the one before is on the
/// screen, so that it is finished just before the following refresh. All times
/// in milliseconds.
#[derive(Default)]
struct Refresh {
    hold: f64,
    /// How long a finished frame should wait for its refresh.
    spare: f64,
    /// Between two refreshes, the shortest seen lately.
    beat: f64,
    /// What a frame usually takes from the controls to the finished picture.
    work: f64,
    /// Refreshes without a miss, and how many it takes to try a later start.
    calm: f64,
    patience: f64,
    count: u32,
    missed: u32,
}
impl Refresh {
    /// `gap`: from the refresh before to this one. `work`: from this frame's
    /// controls to its finished picture. `slack`: from there to the refresh.
    fn next(&mut self, gap: f64, work: f64, slack: f64) -> f64 {
        if gap > 100. {
            return self.hold; // a map was loading, or nothing was on the screen
        }
        if self.beat == 0. {
            *self = Self {
                beat: gap,
                work,
                patience: 10_000.,
                ..Self::default()
            };
        }
        self.beat = gap.min(self.beat * 1.002);
        self.count += 1;
        let least = self.beat * 0.1 + 0.4;
        let usual = work < self.work * 1.5;
        self.work += (work.min(self.work * 2.) - self.work) / 32.;
        if gap > self.beat * 1.5 {
            self.calm = 0.;
            self.missed += 1;
            // An ordinary frame and still too late: it was held back too long.
            // A stutter would have been late anyway and teaches nothing.
            if usual && self.hold > 0. {
                self.spare = (self.spare * 1.5 + 0.1).min(self.beat);
                self.patience = (self.patience * 2.).min(600_000.);
                self.hold -= self.spare;
            }
        } else {
            self.calm += gap;
            if self.calm > self.patience {
                self.calm = 0.;
                self.spare *= 0.9;
            }
            let over = slack - self.spare;
            self.hold += if over < 0. { over / 2. } else { over / 8. };
        }
        self.spare = self.spare.max(least);
        self.hold = self.hold.max(0.);
        self.hold
    }
}

#[derive(Default)]
pub struct Pace {
    beat: Beat,
    sleeper: Sleeper,
    card: Card,
    refresh: Refresh,
    read: Option<Instant>,
    shown: Option<Instant>,
    /// Frames until the screen is asked again after it gave no answer.
    blind: u32,
    /// The frame cap decided when this frame started, not the screen.
    capped: bool,
}
impl Pace {
    /// Right before the next frame reads the controls. `mode` is r_lowlatency.
    /// Returns how much of the wait was for the card or the screen.
    pub fn wait(
        &mut self,
        gpu: &mut Video,
        period: Duration,
        vsync: bool,
        mode: u8,
    ) -> crate::Result<Duration> {
        let start = Instant::now();
        gpu.follow_frames(mode > 1 || (mode > 0 && vsync));
        if mode > 0 && !(vsync && self.screen(gpu)?) {
            self.shown = None;
            if mode > 1 {
                gpu.wait_done()?;
            } else {
                gpu.wait_before_input()?;
                let hold = self.card.next(ms(start.elapsed()));
                self.hold(hold);
            }
        }
        let waited = start.elapsed();
        let now = Instant::now();
        let due = self.beat.next(now, period);
        self.capped = due.is_some_and(|due| due > now);
        if let Some(due) = due {
            self.sleeper.until(due);
        }
        self.read = Some(Instant::now());
        Ok(waited)
    }
    /// Vsync. False if this system can't tell when a frame was shown.
    fn screen(&mut self, gpu: &mut Video) -> crate::Result<bool> {
        if self.blind > 0 {
            self.blind -= 1;
            return Ok(false);
        }
        gpu.wait_done()?;
        let done = Instant::now();
        if !gpu.wait_shown(Duration::from_millis(50)) {
            self.blind = 100;
            return Ok(false);
        }
        let shown = Instant::now();
        let before = self.shown.replace(shown);
        // Below the refresh rate every frame starts on the cap's beat. Its
        // distances say nothing about the screen.
        if let (Some(before), Some(read), false) = (before, self.read, self.capped) {
            let hold = self
                .refresh
                .next(ms(shown - before), ms(done - read), ms(shown - done));
            self.hold(hold);
        }
        Ok(true)
    }
    /// For --profile-frames.
    pub fn report(&self) {
        let r = &self.refresh;
        if r.count > 0 {
            println!(
                "vsync {{\"refreshes\":{},\"missed\":{},\"every_ms\":{:.3},\"start_after_ms\":{:.3},\"spare_ms\":{:.3}}}",
                r.count, r.missed, r.beat, r.hold, r.spare
            );
        }
    }
    fn hold(&mut self, time: f64) {
        if time > 0. {
            self.sleeper
                .until(Instant::now() + Duration::from_secs_f64(time * 1e-3));
        }
    }
}
fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

#[cfg(test)]
mod tests;
