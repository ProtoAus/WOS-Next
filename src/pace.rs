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

/// With vsync: when a frame starts, so that it is finished just before the
/// refresh after the one before. All times in milliseconds.
#[derive(Default)]
struct Refresh {
    /// From a refresh to the start of the next frame.
    hold: f64,
    /// How long a finished frame should wait for its refresh.
    spare: f64,
    /// Between two refreshes, as the system says it.
    beat: f64,
    /// When the last picture really appeared, as far as is known. On a busy
    /// computer the news of it comes late, but never early.
    seen: f64,
    /// How late the news comes, usually.
    late: f64,
    /// The frame on its way was held back.
    held: bool,
    /// Pictures that came too soon for the beat, less those that didn't.
    early: u32,
    /// What a frame usually takes from the controls to the finished picture.
    work: f64,
    /// Time without a miss, time since something was learnt from one, and how
    /// much of that it takes to try a later start.
    calm: f64,
    good: f64,
    patience: f64,
    count: u32,
    missed: u32,
}
impl Refresh {
    /// `read`: when this frame read the controls. `done`: when its picture was
    /// finished. `news`: when the game heard that it is on the screen. `beat`:
    /// what the system says about the screen, 0 if it doesn't. It isn't guessed
    /// from the pictures: once every second refresh is missed, that looks like
    /// a slower screen. Returns when the next frame should start.
    fn next(&mut self, read: f64, done: f64, news: f64, beat: f64) -> f64 {
        let (before, work) = (self.seen, done - read);
        if self.beat != beat {
            *self = Self {
                beat,
                work,
                late: beat, // until it is known better
                patience: 10_000.,
                ..Self::default()
            };
        }
        self.seen = news;
        if beat == 0. || self.early > 50 {
            return news; // unknown, or this is the answer for another screen
        }
        if news - before > 100. {
            return news + self.hold; // a map was loading, or nothing was shown
        }
        // The rhythm goes on, whenever the news comes. If it did shift, this
        // follows in small steps, and until then frames start a bit early.
        let beats = ((news - before) / beat + 0.1).floor().max(1.);
        self.seen = news.min(before + beats * beat * 1.03);
        let gap = self.seen - before;
        self.early = if gap < beat * 0.75 {
            self.early + 1
        } else {
            self.early.saturating_sub(1)
        };
        self.count += 1;
        self.late += ((news - self.seen).min(beat) - self.late) / 32.;
        let least = beat * 0.1 + 0.4;
        let usual = work < self.work * 1.5;
        self.work += (work.min(self.work * 2.) - self.work) / 32.;
        if gap > beat * 1.5 {
            let calm = std::mem::take(&mut self.calm);
            self.missed += 1;
            // An ordinary frame and still too late: it was held back too long,
            // if that happens again and again. A stutter, a hiccup after many
            // good frames or a busy computer teach nothing.
            if usual && self.held && calm < 10_000. && self.late < beat * 0.12 {
                // More than half a refresh only if it can't be anything else.
                let most = if calm < 500. { beat } else { beat / 2. };
                self.spare = (self.spare * 1.5 + 0.1).min(most.max(self.spare));
                self.patience = (self.patience * 2.).min(600_000.);
                self.hold -= self.spare;
                self.good = 0.;
            }
        } else {
            self.calm += gap;
            self.good += gap;
            if self.good > self.patience {
                self.good = 0.;
                self.spare *= 0.9;
            }
            let over = self.seen - done - self.spare - self.late;
            self.hold += if over < 0. { over / 2. } else { over / 8. };
        }
        self.spare = self.spare.max(least);
        // Whatever the screen answers, never more than one refresh.
        self.hold = self.hold.clamp(0., beat);
        self.held = self.seen + self.hold > news;
        self.seen + self.hold
    }
}

#[derive(Default)]
pub struct Pace {
    beat: Beat,
    sleeper: Sleeper,
    card: Card,
    refresh: Refresh,
    /// All times for `refresh` count from here.
    zero: Option<Instant>,
    read: Option<Instant>,
    /// Frames until the screen is asked again after it gave no answer.
    blind: u32,
    /// Between two refreshes as the system says it, and frames until it is
    /// asked again: the window may be on another screen by then.
    beat_said: f64,
    ask: u32,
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
            if mode > 1 {
                gpu.wait_done()?;
            } else {
                gpu.wait_before_input()?;
                let hold = self.card.next(ms(start.elapsed()));
                self.hold(hold);
            }
            if vsync {
                gpu.take_picture()?;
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
        // Some systems call a frame shown while it still waits for its
        // refresh. The next picture is free only after that.
        gpu.take_picture()?;
        let shown = Instant::now();
        // Below the refresh rate every frame starts on the cap's beat. Its
        // distances say nothing about the screen.
        if let (Some(read), false) = (self.read, self.capped) {
            if self.ask == 0 {
                self.beat_said = gpu.refresh_time();
                self.ask = 100;
            }
            self.ask -= 1;
            let zero = *self.zero.get_or_insert(read);
            let at = |time: Instant| ms(time - zero);
            let due = self
                .refresh
                .next(at(read), at(done), at(shown), self.beat_said);
            self.sleeper
                .until(zero + Duration::from_secs_f64(due * 1e-3));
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
