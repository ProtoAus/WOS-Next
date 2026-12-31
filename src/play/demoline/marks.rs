// SPDX-License-Identifier: GPL-2.0-or-later
//! What a line is marked with: where a run came down, left a ramp or the
//! ground, jumped, turned over at a top or a bottom, and went on from a save.
//! Each with the speed and the energy there. After the lines of WOS.
use crate::scene::V;

/// A ramp is still ridden this long after the last touch, in seconds.
const HOLD: f32 = 0.08;
/// A top or a bottom stands clear by so much on both sides.
const CLEAR: f32 = 8.;
/// Up at least as fast as this, off the ground with the jump key: a jump.
const UP: f32 = 100.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Land,
    Leave,
    Jump,
    Top,
    Bottom,
    /// A save was loaded here.
    Load,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mark {
    pub sort: Sort,
    /// In ticks of the recording.
    pub at: f32,
    pub pos: V,
    /// Sideways, in units a second.
    pub speed: f32,
    /// The height all of its energy would reach.
    pub level: f32,
    /// What touching a ramp did to that.
    pub boarding: Option<f32>,
}

/// One tick of a run.
#[derive(Clone, Copy, Default, Debug)]
pub struct Moment {
    pub tick: u32,
    pub pos: V,
    pub vel: V,
    pub grounded: bool,
    /// Touching a ramp in this very tick.
    pub ramp: bool,
    /// The jump key is down.
    pub jump: bool,
    /// Not flown to: a teleport, or the first of all.
    pub apart: bool,
    /// The first one after a load.
    pub loaded: bool,
    pub gravity: f32,
    pub dt: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum On {
    Ground,
    Ramp,
    Air,
}

/// A turn that waits until the run has moved on from it.
#[derive(Clone, Copy)]
struct Turn {
    mark: Mark,
    /// Beside a mark that says it already.
    covered: bool,
}

#[derive(Default)]
pub struct Marker {
    /// By time.
    pub marks: Vec<Mark>,
    was: Option<(On, Moment)>,
    /// The jump key was down on this ground.
    jumping: bool,
    /// When a ramp was touched last, if it is still ridden.
    touched: Option<u32>,
    /// The last touch of this ride: where it is left.
    ride: Option<Moment>,
    /// The tick before has a mark.
    marked: bool,
    turn: Option<Turn>,
    turned: Option<Sort>,
    /// The height of the last turn, or where counting began.
    z: f32,
}

fn level(m: &Moment, vel: V) -> f32 {
    let [x, y, z] = vel;
    m.pos[2] + (x * x + y * y + z * z) / (2. * m.gravity.max(1.))
}

fn mark(sort: Sort, m: &Moment) -> Mark {
    Mark {
        sort,
        at: m.tick as f32,
        pos: m.pos,
        speed: m.vel[0].hypot(m.vel[1]),
        level: level(m, m.vel),
        boarding: None,
    }
}

impl Marker {
    fn put(&mut self, m: Mark) {
        // A turn or a ride is only known to be over some ticks later.
        let i = self.marks.partition_point(|o| o.at <= m.at);
        self.marks.insert(i, m);
    }

    /// Every tick, in order.
    pub fn add(&mut self, m: Moment) {
        if m.apart {
            self.touched = None;
        }
        if m.ramp {
            self.touched = Some(m.tick);
        }
        let held = |t: u32| (m.tick - t) as f32 * m.dt <= HOLD;
        self.touched = self.touched.filter(|&t| held(t));
        let on = match self.touched {
            _ if m.grounded => On::Ground,
            Some(_) => On::Ramp,
            None => On::Air,
        };
        if m.loaded {
            self.put(mark(Sort::Load, &m));
        }
        if m.apart || m.loaded {
            self.ride = None;
        }
        let was = self.was.filter(|_| !m.apart);
        let contact = was.filter(|(old, _)| *old != on);
        if let Some((old, before)) = contact {
            self.edge(old, on, &before, &m);
        }
        let here = contact.is_some();
        match was {
            Some((old, before)) if on != On::Ground && old != On::Ground && !m.loaded => {
                let covered = here || self.marked;
                self.turns(&before, &m, covered);
            }
            _ => {
                // Coming down on the ground is the far side of a turn as well.
                if was.is_some_and(|(old, _)| old != On::Ground) && !m.loaded {
                    self.passed(m.pos[2]);
                }
                (self.turn, self.turned, self.z) = (None, None, m.pos[2]);
            }
        }
        self.marked = here;
        if on != On::Ramp {
            self.ride = None;
        } else if m.ramp || self.ride.is_none() {
            self.ride = Some(m);
        }
        self.jumping = on == On::Ground && (self.jumping || m.jump);
        self.was = Some((on, m));
    }

    fn edge(&mut self, old: On, on: On, before: &Moment, m: &Moment) {
        match (old, on) {
            (On::Air, On::Ramp) if !m.loaded => {
                // How fast it came, and what the ramp took of it.
                let came = level(before, before.vel);
                self.put(Mark {
                    speed: before.vel[0].hypot(before.vel[1]),
                    level: came,
                    boarding: Some(level(m, m.vel) - came),
                    ..mark(Sort::Land, m)
                });
            }
            (_, On::Ground | On::Ramp) => self.put(mark(Sort::Land, m)),
            // Never a jump: the key may be down through a whole ride.
            (On::Ramp, On::Air) => {
                let left = self.ride.unwrap_or(*m);
                self.put(mark(Sort::Leave, &left));
            }
            (_, On::Air) => {
                let jumped = (self.jumping || m.jump) && m.vel[2] > UP;
                if jumped {
                    // Down and up again at once: the jump says both.
                    let near = |l: &mut Mark| l.sort == Sort::Land && m.tick as f32 - l.at < 1.5;
                    self.marks.pop_if(near);
                }
                self.put(mark(if jumped { Sort::Jump } else { Sort::Leave }, m));
            }
        }
    }

    /// The run is at this height now. Is it clear of the turn that waits?
    fn passed(&mut self, z: f32) {
        let clear = |t: &mut Turn| match t.mark.sort {
            Sort::Top => t.mark.pos[2] - z >= CLEAR,
            _ => z - t.mark.pos[2] >= CLEAR,
        };
        if let Some(t) = self.turn.take_if(clear) {
            if !t.covered {
                self.put(t.mark);
            }
            (self.turned, self.z) = (Some(t.mark.sort), t.mark.pos[2]);
        }
    }

    fn turns(&mut self, a: &Moment, b: &Moment, covered: bool) {
        let (up, now) = (a.vel[2], b.vel[2]);
        let sort = match (up > 0., now > 0.) {
            (true, false) => Some(Sort::Top),
            (false, true) => Some(Sort::Bottom),
            _ => None,
        };
        let turn = sort.map(|sort| {
            // Between the two ticks, where it went neither up nor down.
            let f = if up == now {
                1.
            } else {
                (up / (up - now)).clamp(0., 1.)
            };
            let part = |a: V, b: V| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f);
            let mut m = *b;
            (m.pos, m.vel) = (part(a.pos, b.pos), part(a.vel, b.vel));
            m.pos[2] = a.pos[2] + 0.5 * up * f * b.dt;
            m.vel[2] = 0.;
            Mark {
                at: a.tick as f32 + f,
                ..mark(sort, &m)
            }
        });
        let z = match (&self.turn, &turn) {
            (Some(w), Some(t)) if w.mark.sort == Sort::Top => b.pos[2].min(t.pos[2]),
            (Some(_), Some(t)) => b.pos[2].max(t.pos[2]),
            _ => b.pos[2],
        };
        self.passed(z);
        let Some(mark) = turn else { return };
        let above = |z: f32| match mark.sort {
            Sort::Top => mark.pos[2] - z,
            _ => z - mark.pos[2],
        };
        let new = match &self.turn {
            // Once more before it was clear: the further one.
            Some(w) if w.mark.sort == mark.sort => above(w.mark.pos[2]) > 0.,
            // Only a wobble.
            Some(_) => false,
            None => self.turned != Some(mark.sort) && above(self.z) >= CLEAR,
        };
        if new {
            self.turn = Some(Turn { mark, covered });
        }
    }

    /// Nothing follows, or somebody else goes on from here.
    pub fn end(&mut self) {
        if let Some(t) = self.turn.take().filter(|t| !t.covered) {
            self.put(t.mark);
        }
    }

    /// Those of some ticks.
    pub fn between(&self, from: f32, to: f32) -> &[Mark] {
        let a = self.marks.partition_point(|m| m.at < from);
        let b = self.marks.partition_point(|m| m.at <= to);
        &self.marks[a..b.max(a)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flown by hand: what holds on each tick, from a start.
    struct Way {
        m: Moment,
        marker: Marker,
    }
    impl Way {
        fn new(z: f32, vel: V) -> Self {
            Self {
                m: Moment {
                    pos: [0., 0., z],
                    vel,
                    apart: true,
                    gravity: 800.,
                    dt: 0.015,
                    ..Moment::default()
                },
                marker: Marker::default(),
            }
        }
        fn on(&mut self, n: u32, change: impl Fn(&mut Moment)) {
            for _ in 0..n {
                let old = self.m.vel;
                change(&mut self.m);
                for i in 0..3 {
                    self.m.pos[i] += (old[i] + self.m.vel[i]) * 0.5 * self.m.dt;
                }
                self.marker.add(self.m);
                self.m.tick += 1;
                (self.m.apart, self.m.loaded) = (false, false);
            }
        }
        fn sorts(&self) -> Vec<Sort> {
            assert!(self.marker.marks.is_sorted_by(|a, b| a.at <= b.at));
            self.marker.marks.iter().map(|m| m.sort).collect()
        }
    }
    fn fall(m: &mut Moment) {
        (m.grounded, m.ramp, m.jump) = (false, false, false);
        m.vel[2] -= 12.;
    }
    fn walk(m: &mut Moment) {
        (m.grounded, m.vel[2]) = (true, 0.);
    }

    #[test]
    fn a_jump_has_a_start_a_top_and_a_landing() {
        let mut w = Way::new(0., [250., 0., 0.]);
        w.on(5, walk);
        w.on(1, |m| {
            (m.grounded, m.jump, m.vel[2]) = (false, true, 300.);
        });
        w.on(49, fall);
        w.on(3, walk);
        assert_eq!(w.sorts(), [Sort::Jump, Sort::Top, Sort::Land]);
        let top = w.marker.marks[1];
        // 300 up at 800 units/s^2: 56 high, after 25 ticks.
        assert!((top.at - 30.).abs() < 0.01 && top.speed == 250., "{top:?}");
        let energy = 250f32.powi(2) / 1600.;
        assert!((top.level - top.pos[2] - energy).abs() < 0.01);
        // Again the moment it lands: one mark for both.
        w.on(1, |m| {
            (m.grounded, m.jump, m.vel[2]) = (false, true, 300.);
        });
        assert_eq!(
            w.sorts()[2..],
            [Sort::Land, Sort::Jump],
            "stood three ticks"
        );
        w.on(49, fall);
        w.on(1, walk);
        w.on(1, |m| {
            (m.grounded, m.jump, m.vel[2]) = (false, true, 300.);
        });
        assert_eq!(w.sorts()[4..], [Sort::Top, Sort::Jump]);
    }

    #[test]
    fn a_ramp_reads_the_speed_before_it_and_the_loss() {
        let mut w = Way::new(500., [900., 0., 0.]);
        w.on(20, fall);
        let came = w.m;
        w.on(1, |m| {
            m.ramp = true;
            m.vel = [850., 100., -150.];
        });
        // Down, through its bottom and up; the touch comes and goes.
        w.on(60, |m| {
            m.ramp = m.tick % 4 != 0;
            m.vel[2] += 10.;
        });
        let last = w.m;
        w.on(60, fall);
        assert_eq!(
            w.sorts(),
            [Sort::Land, Sort::Bottom, Sort::Leave, Sort::Top]
        );
        let [land, bottom, leave, _] = w.marker.marks[..] else {
            panic!()
        };
        assert_eq!(land.speed, 900.);
        assert!((land.level - level(&came, came.vel)).abs() < 1e-3);
        let after = level(
            &Moment {
                pos: land.pos,
                ..came
            },
            [850., 100., -150.],
        );
        assert!((land.boarding.unwrap() - (after - land.level)).abs() < 1e-3);
        assert!(land.boarding.unwrap() < 0. && bottom.boarding.is_none());
        assert!((bottom.at - 35.).abs() < 0.1, "{bottom:?}");
        // At the last touch, not when the hold ran out.
        assert!(last.tick as f32 - leave.at <= 2., "{leave:?} {last:?}");
    }

    #[test]
    fn wobbles_and_teleports_mark_nothing_and_a_load_is_marked() {
        let mut w = Way::new(500., [900., 0., 0.]);
        // Up and down by a unit or two, over and over.
        for i in 0..40 {
            w.on(5, |m| {
                m.ramp = true;
                m.vel[2] = if i % 2 == 0 { 20. } else { -20. };
            });
        }
        assert_eq!(w.sorts(), []);
        // Away in the middle of a ride, into the air somewhere else.
        w.m.apart = true;
        w.m.pos = [9000., 0., 0.];
        w.on(30, fall);
        assert_eq!(w.sorts(), []);
        w.m.loaded = true;
        w.on(30, fall);
        assert_eq!(w.sorts(), [Sort::Load]);
        assert_eq!(w.marker.between(0., 100.).len(), 0);
        assert_eq!(w.marker.between(200., 260.).len(), 1);
        // The end of a stretch keeps a top that nobody has confirmed.
        w.on(1, |m| m.vel[2] = 200.);
        w.on(18, fall);
        assert_eq!(w.sorts(), [Sort::Load, Sort::Bottom]);
        w.marker.end();
        assert_eq!(w.sorts(), [Sort::Load, Sort::Bottom, Sort::Top]);
    }
}
