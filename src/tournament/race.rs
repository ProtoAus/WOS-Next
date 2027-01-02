// SPDX-License-Identifier: GPL-2.0-or-later
//! Observe *simulation* edges, not the frame HUD or personal-best recorder.
use crate::{
    course::{Course, Kind},
    play::Game,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use surf_rooms::cup::Action;

#[derive(Default)]
pub(super) struct Attempts {
    serial: u32,
    active: Option<(u32, u64)>,
    next_sample: Option<Instant>,
    queue: VecDeque<Action>,
    /// Starts and ends of the latest runs, in case a connection lost some.
    log: VecDeque<Action>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Edge {
    Idle,
    Running(u64),
    Finished(u64),
}
fn edge(course: &Course) -> Edge {
    let run = course.attempt();
    if run.single() || run.leg().0 != 0 || run.kinds()[0] != Kind::Clean {
        return Edge::Idle;
    }
    let us = (run.clock().unwrap_or_default() * 1e6).round() as u64;
    if run.running() {
        Edge::Running(us)
    } else if run.over() {
        Edge::Finished(us)
    } else {
        Edge::Idle
    }
}
fn milestone(course: &Course) -> Option<u16> {
    let d = course.display(0.);
    // Stages and gates can overlap. Never infer progress through a loop from XYZ.
    if d.stages > 1 {
        Some((1000 * d.stage.saturating_sub(1) / d.stages) as u16)
    } else if d.gates_total > 0 {
        Some((1000 * d.gates / (d.gates_total + 1)) as u16)
    } else {
        None
    }
}
impl Attempts {
    pub(super) fn observe(&mut self, g: &Game, allow_start: bool, online: bool, now: Instant) {
        let Some(action) = self.edge(g, allow_start, now) else {
            return;
        };
        if matches!(action, Action::Progress { .. }) {
            // Only worth something while it is fresh.
            if online && self.queue.len() < 16 {
                self.queue.push_back(action);
            }
            return;
        }
        if self.log.len() == 64 {
            self.log.pop_front();
        }
        self.log.push_back(action.clone());
        self.queue.push_back(action);
    }
    /// A new connection: what of my runs has the server not seen yet?
    /// `last` is the newest attempt it knows, `open` whether that still runs.
    pub(super) fn reconnected(&mut self, last: u32, open: bool) {
        self.serial = self.serial.max(last);
        self.queue = self
            .log
            .iter()
            .filter(|a| match a {
                Action::Start(n) => *n > last,
                Action::Cancel(n) | Action::Finish { attempt: n, .. } => {
                    *n > last || open && *n == last
                }
                _ => false,
            })
            .cloned()
            .collect();
    }
    pub(super) fn flush(&mut self, mut send: impl FnMut(Action) -> bool) {
        while self.queue.front().is_some_and(|a| send(a.clone())) {
            self.queue.pop_front();
        }
    }
    fn edge(&mut self, g: &Game, allow_start: bool, now: Instant) -> Option<Action> {
        let state = if g.watching() || g.noclip || g.finder.observing() {
            Edge::Idle
        } else {
            g.course.as_ref().map_or(Edge::Idle, edge)
        };
        if let Some(event) = self.transition(state, allow_start) {
            return Some(event);
        }
        let (attempt, elapsed) = self.active?;
        if self.next_sample.is_some_and(|at| at > now) {
            return None;
        }
        self.next_sample = Some(now + Duration::from_millis(250));
        Some(Action::Progress {
            attempt,
            elapsed,
            progress: milestone(g.course.as_ref()?),
        })
    }
    fn transition(&mut self, state: Edge, allow_start: bool) -> Option<Action> {
        match (self.active, state) {
            (Some((attempt, prev)), Edge::Finished(elapsed)) if elapsed > 0 && elapsed >= prev => {
                self.active = None;
                Some(Action::Finish { attempt, elapsed })
            }
            (Some((attempt, prev)), Edge::Running(us)) if us >= prev => {
                self.active = Some((attempt, us));
                None
            }
            // Only a fresh departure is a start. Restoring a tape mid-attempt
            // or receiving LastRun never converts a prior run into a new one.
            (_, Edge::Running(0)) if allow_start => {
                self.serial = self.serial.checked_add(1)?;
                self.active = Some((self.serial, 0));
                self.next_sample = None;
                Some(Action::Start(self.serial))
            }
            (Some((id, _)), _) => {
                self.active = None;
                Some(Action::Cancel(id))
            }
            _ => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use Edge::*;
    #[test]
    fn actual_course_edges_produce_one_full_course_finish() {
        use crate::course::display_tests::{fixture, step};
        let mut course = fixture();
        let mut a = Attempts::default();
        let mut events = Vec::new();
        for (x, y) in [
            (0., 0.),
            (0., 100.),
            (100., 200.),
            (200., 300.),
            (300., 400.),
            (400., 500.),
            (500., 600.),
        ] {
            step(&mut course, x, y);
            if let Some(act) = a.transition(edge(&course), true) {
                events.push(act);
            }
            if y == 200. {
                assert_eq!(milestone(&course), Some(333));
            }
        }
        assert_eq!(
            events,
            [
                Action::Start(1),
                Action::Finish {
                    attempt: 1,
                    elapsed: 75_000
                }
            ]
        );
        course.arm(0, 1);
        step(&mut course, 0., 100.);
        assert_eq!(edge(&course), Idle);
    }
    #[test]
    fn overtime_is_only_the_original_attempt_and_not_pb_gated() {
        let mut a = Attempts::default();
        assert_eq!(a.transition(Running(5_000_000), true), None);
        assert_eq!(a.transition(Running(0), true), Some(Action::Start(1)));
        assert_eq!(a.transition(Running(43_200_000), true), None);
        assert_eq!(
            a.transition(Finished(46_110_000), false),
            Some(Action::Finish {
                attempt: 1,
                elapsed: 46_110_000
            })
        );
        assert_eq!(a.transition(Finished(46_110_000), false), None);
        assert_eq!(a.transition(Running(0), false), None);
    }
    #[test]
    fn a_new_connection_gets_exactly_the_edges_the_last_one_lost() {
        let done = |n| Action::Finish {
            attempt: n,
            elapsed: 9,
        };
        let all = [
            Action::Start(1),
            done(1),
            Action::Start(2),
            Action::Cancel(2),
            Action::Start(3),
        ];
        for (last, open, from) in [
            (0, false, 0),
            (1, true, 1),
            (1, false, 2),
            (2, true, 3),
            (3, true, 5),
        ] {
            let mut a = Attempts {
                log: all.clone().into(),
                serial: 3,
                ..Default::default()
            };
            a.reconnected(last, open);
            assert_eq!(a.queue, &all[from..]);
            let mut room = 2;
            a.flush(|_| {
                room -= 1;
                room >= 0
            });
            assert_eq!(a.queue.len(), (all.len() - from).saturating_sub(2));
        }
        // After a reboot the numbers go on where the server is.
        let mut a = Attempts::default();
        a.reconnected(7, false);
        assert_eq!(a.transition(Running(0), true), Some(Action::Start(8)));
    }
    #[test]
    fn stage_retry_preserves_clock_but_full_reset_ends_chase() {
        let mut a = Attempts::default();
        a.transition(Running(0), true);
        a.transition(Running(10), true);
        assert_eq!(a.transition(Running(11), false), None);
        assert_eq!(a.transition(Idle, false), Some(Action::Cancel(1)));
        assert_eq!(a.transition(Running(0), false), None);
        assert_eq!(a.transition(Finished(20), false), None);
    }
}
