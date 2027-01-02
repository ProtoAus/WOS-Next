// SPDX-License-Identifier: GPL-2.0-or-later
//! Collect only processed movement, never raw chat, menu events or coordinates.
//!
//! Every input has a 15 ms slot on the race clock and is kept until the server
//! confirms it. So nothing is lost when the connection drops: the next one
//! sends the rest. Time this game did not simulate leaves its slots empty.
use crate::play::Game;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use surf_rooms::cup::{Action, BATCH};

const SLOT: Duration = Duration::from_millis(15);
// One minute. After that the server has given up on the run as well.
const KEPT: usize = 4096;
// One render frame simulates at most 250 ms. A larger gap is lost for good.
const FRAME: u32 = 16;

#[derive(Default)]
pub(super) struct Inputs {
    go: Option<Instant>,
    next: u32,
    frames: VecDeque<(u32, [u8; 24])>,
    /// How many of `frames` this connection has already sent.
    sent: usize,
    finished: bool,
    urgent: bool,
    /// The server is not following this run. It waits for a main start.
    pub(super) stray: bool,
}
impl Inputs {
    /// The server's clock, from how much of the round it says is left. That
    /// news is always a little old, so this can only be late, never early.
    pub(super) fn sync(&mut self, go: Instant) {
        // A suspended computer stops its own clock, not the race.
        if self.go.is_none_or(|old| go + Duration::from_secs(1) < old) {
            self.go = Some(go);
        }
    }
    fn push(&mut self, frame: [u8; 24]) {
        self.frames.push_back((self.next, frame));
        self.next += 1;
    }
    pub(super) fn sample(&mut self, g: &mut Game, view: [f32; 2], now: Instant) {
        let wall = self.go.map_or(0, |go| {
            now.saturating_duration_since(go).as_nanos() / SLOT.as_nanos()
        }) as u32;
        if wall > self.next + FRAME + 4 {
            self.next = wall - FRAME;
        }
        let restart = std::mem::take(&mut g.cup_restart);
        let moved = std::mem::take(&mut g.cup_moved);
        if moved && restart != 2 && !self.stray {
            // Put the server's rider back at the start. That ends the run
            // there too, and nobody waits for it at the end of the round.
            let mut stop = [0; 24];
            stop[21] = 2;
            self.push(stop);
            self.lose(g);
        }
        if self.stray && restart != 2 {
            g.cup_stray = true;
            return;
        }
        self.stray = false;
        let c = &g.cmd;
        let mut f = [0u8; 24];
        for (i, n) in [c.forward, c.side, c.up, view[0], view[1]]
            .into_iter()
            .enumerate()
        {
            f[i * 4..i * 4 + 4].copy_from_slice(&n.to_le_bytes());
        }
        f[20] = (c.jump | c.duck << 1 | c.walk << 2) as u8;
        f[21] = restart;
        self.push(f);
        // Regular batches run at 16.7 Hz. Edges are flushed immediately so
        // crossing the finish before the buzzer doesn't wait for another tick.
        self.urgent |= g.course.as_ref().is_some_and(|c| {
            let a = c.attempt();
            let finish = a.over() && !self.finished;
            self.finished = a.over();
            (a.running() && a.clock() == Some(0.)) || finish
        });
        if self.frames.len() > KEPT {
            self.frames.clear();
            self.sent = 0;
            self.lose(g);
        }
    }
    fn lose(&mut self, g: &mut Game) {
        self.stray = true;
        self.urgent = true;
        g.cup_stray = true;
    }
    /// What the server has, and whether it is following at all.
    pub(super) fn confirm(&mut self, g: &mut Game, resume: u32, resync: bool) {
        while self.frames.front().is_some_and(|(slot, _)| *slot < resume) {
            self.frames.pop_front();
            self.sent = self.sent.saturating_sub(1);
        }
        self.next = self.next.max(resume);
        // A main start on its way there, or about to be sampled, settles it.
        if resync
            && !self.stray
            && g.cup_restart != 2
            && !self.frames.iter().any(|(_, f)| f[21] == 2)
        {
            self.lose(g);
        }
    }
    /// A new connection knows nothing of what the last one sent.
    pub(super) fn reconnected(&mut self) {
        self.sent = 0;
        self.urgent = true;
    }
    pub(super) fn flush(&mut self, mut send: impl FnMut(Action) -> bool) {
        loop {
            let rest = self.frames.range(self.sent..);
            let Some(&(first, _)) = rest.clone().next() else {
                self.urgent = false;
                return;
            };
            let data: Vec<_> = rest
                .clone()
                .take(BATCH)
                .enumerate()
                .take_while(|(i, (slot, _))| *slot == first + *i as u32)
                .map(|(_, (_, frame))| *frame)
                .collect();
            let count = data.len();
            if !self.urgent && count == rest.len() && count < 4 {
                return;
            }
            if !send(Action::Inputs { first, data }) {
                return;
            }
            self.sent += count;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{console::Console, course::Kind, play::local_job::cup::world};
    use std::{
        collections::HashMap,
        io::{Read, Write},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
    };

    fn first(a: &Action) -> (u32, usize) {
        let Action::Inputs { first, data } = a else {
            panic!()
        };
        (*first, data.len())
    }
    fn sent(i: &mut Inputs, mut room: usize) -> Vec<(u32, usize)> {
        let mut out = vec![];
        i.flush(|a| {
            if room == 0 {
                return false;
            }
            room -= 1;
            out.push(first(&a));
            true
        });
        out
    }

    #[test]
    fn slots_follow_the_race_clock_and_wait_for_confirmation() {
        let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        let mut i = Inputs::default();
        let go = Instant::now();
        i.sync(go);
        g.cup_restart = 2;
        let mut tick = 0;
        let mut play = |i: &mut Inputs, g: &mut Game, n: u32| {
            for _ in 0..n {
                i.sample(g, [0.; 2], go + SLOT * tick);
                tick += 1;
            }
        };
        play(&mut i, &mut g, 3);
        assert!(sent(&mut i, 9).is_empty());
        play(&mut i, &mut g, 2);
        assert_eq!(sent(&mut i, 9), [(0, 5)]);
        // The connection stalls: everything waits, then goes in large parts.
        play(&mut i, &mut g, 200);
        assert_eq!(sent(&mut i, 1), [(5, 64)]);
        assert_eq!(sent(&mut i, 9), [(69, 64), (133, 64), (197, 8)]);
        // A new one sends what was never confirmed, from exactly there.
        i.confirm(&mut g, 100, false);
        i.reconnected();
        assert_eq!(sent(&mut i, 9), [(100, 64), (164, 41)]);
        i.confirm(&mut g, 205, false);
        assert!(i.frames.is_empty() && !i.stray);
        // One lost second leaves a gap, and nothing else.
        play(&mut i, &mut g, 4);
        i.sample(&mut g, [0.; 2], go + SLOT * 275);
        i.reconnected();
        assert_eq!(sent(&mut i, 9), [(205, 4), (259, 1)]);
        // A minute without any connection is too long for the run.
        for n in 0..KEPT as u32 {
            i.sample(&mut g, [0.; 2], go + SLOT * (276 + n));
        }
        assert!(i.stray && g.cup_stray && i.frames.is_empty());
        // The next main start is judged again, on a clock that went on.
        g.cup_restart = 2;
        i.sample(&mut g, [0.; 2], go + SLOT * 9_000);
        assert_eq!(sent(&mut i, 9), [(8_984, 1)]);
        assert!(!i.stray);
    }

    #[test]
    fn a_server_that_lost_track_is_believed_unless_a_start_is_coming() {
        let mut g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        let mut i = Inputs::default();
        let now = Instant::now();
        g.cup_restart = 2;
        i.confirm(&mut g, 0, true);
        assert!(!i.stray);
        i.sample(&mut g, [0.; 2], now);
        i.confirm(&mut g, 0, true);
        assert!(!i.stray);
        i.sample(&mut g, [0.; 2], now);
        i.confirm(&mut g, 1, true);
        assert!(i.stray && g.cup_stray);
    }

    // The real rules on both sides: the desktop's own game against the
    // server's process. WOS_CUP_CHECKER is the built wos-local-check,
    // WOS_CUP_MAPS its maps, WOS_CUP_MAP one of them.
    struct Duel {
        g: Game,
        c: Console,
        i: Inputs,
        p: Child,
        mine: HashMap<u32, (u8, u64)>,
        theirs: HashMap<u32, (u8, u64)>,
    }
    fn state(g: &Game) -> (u8, u64) {
        let a = g.course.as_ref().unwrap().attempt();
        if a.leg().0 != 0 || a.single() || a.kinds()[0] != Kind::Clean {
            return (0, 0);
        }
        let us = (a.clock().unwrap_or_default() * 1e6).round() as u64;
        (if a.over() { 2 } else { u8::from(a.running()) }, us)
    }
    impl Duel {
        fn new(map: &str) -> Self {
            let exe = std::env::var("WOS_CUP_CHECKER").unwrap();
            let root = PathBuf::from(std::env::var("WOS_CUP_MAPS").unwrap());
            let id = Command::new(&exe).arg("--local-job-info").output().unwrap();
            let id = String::from_utf8(id.stdout).unwrap();
            let mut p = Command::new(&exe)
                .arg("--cup")
                .arg(&root)
                .args([map, id.split_whitespace().nth(1).unwrap()])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let mut head = [0; 36];
            p.stdout.as_mut().unwrap().read_exact(&mut head).unwrap();
            let mut duel = Self {
                g: Self::game(&root, map),
                c: Console::new(map, false),
                i: Inputs::default(),
                p,
                mine: HashMap::new(),
                theirs: HashMap::new(),
            };
            duel.g.cup_start().unwrap();
            duel
        }
        fn game(root: &Path, map: &str) -> Game {
            let mut g = world(root, map).unwrap().1;
            g.saves.live();
            g
        }
        fn run(&mut self, cmd: &str) {
            self.c.run(cmd);
            self.g.actions(&mut self.c);
        }
        fn hold(&mut self, r: &mut impl FnMut() -> u32, t: u32) {
            if t.is_multiple_of(20) {
                for k in ["forward", "moveleft", "moveright", "jump", "duck", "speed"] {
                    let on = match k {
                        "forward" => !r().is_multiple_of(4),
                        "duck" | "speed" => r().is_multiple_of(9),
                        _ => r().is_multiple_of(2),
                    };
                    self.c.run(&format!("{}{k}", if on { '+' } else { '-' }));
                }
            }
            self.c.dx = (r() % 61) as f32 - 30.;
            self.c.dy = (r() % 21) as f32 - 10.;
            self.g.look(&mut self.c);
        }
        fn tick(&mut self) {
            self.g.tick(&mut self.c);
            let Some(view) = self.g.cup_view.take() else {
                return;
            };
            self.i.sample(&mut self.g, view, Instant::now());
            if !self.i.stray {
                self.mine.insert(self.i.next - 1, state(&self.g));
            }
            let (p, theirs) = (&mut self.p, &mut self.theirs);
            self.i.urgent = true;
            self.i.flush(|a| {
                let Action::Inputs { first, data } = a else {
                    panic!()
                };
                p.stdin
                    .as_mut()
                    .unwrap()
                    .write_all(data.as_flattened())
                    .unwrap();
                for slot in first..first + data.len() as u32 {
                    let mut r = [0; 11];
                    p.stdout.as_mut().unwrap().read_exact(&mut r).unwrap();
                    theirs.insert(
                        slot,
                        (r[0], u64::from_le_bytes(r[1..9].try_into().unwrap())),
                    );
                }
                true
            });
            let next = self.i.next;
            self.i.confirm(&mut self.g, next, false);
        }
        #[track_caller]
        fn agree(&self, what: &str) {
            assert!(self.mine.len() > 100);
            let wrong = self
                .mine
                .iter()
                .filter(|(slot, s)| self.theirs[slot] != **s);
            let first = wrong.clone().min();
            assert_eq!(
                first,
                None,
                "{what}: {} of {}",
                wrong.count(),
                self.mine.len()
            );
        }
        fn finishes(&self) -> usize {
            self.theirs
                .iter()
                .filter(|(slot, s)| {
                    s.0 == 2
                        && **slot > 0
                        && self.theirs.get(&(*slot - 1)).is_some_and(|b| b.0 != 2)
                })
                .count()
        }
    }
    impl Drop for Duel {
        fn drop(&mut self) {
            let _ = self.p.kill();
            let _ = self.p.wait();
        }
    }
    fn random() -> impl FnMut() -> u32 {
        let mut seed = 0x9e37_79b9_u32;
        move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        }
    }

    #[test]
    #[ignore = "needs WOS_CUP_CHECKER, WOS_CUP_MAPS and WOS_CUP_MAP"]
    fn both_sides_agree_through_practice_and_a_restarted_game() {
        let map = std::env::var("WOS_CUP_MAP").unwrap();
        let mut d = Duel::new(&map);
        let mut r = random();
        let practice = [
            "noclip",
            "sl_save",
            "sl_load",
            "setpos 0 0 500",
            "stage 2",
            "bonus 1",
            "rewind 1",
            "sv_gravity 400",
        ];
        let mut last = vec![];
        for t in 0..6000 {
            d.hold(&mut r, t);
            match r() % 1400 {
                n @ 0..18 => {
                    let cmd = match n {
                        0 => "main",
                        1..4 => "restart",
                        4..12 => practice[n as usize - 4],
                        // Rules back to normal; uncounted until a restart.
                        _ => "sv_gravity 800",
                    };
                    last.push((t, cmd));
                    d.run(cmd);
                }
                _ => {}
            }
            // The player's game dies and comes back as a new process, while
            // the server's world has been running all along.
            if t == 2500 || t == 4500 {
                let root = PathBuf::from(std::env::var("WOS_CUP_MAPS").unwrap());
                let next = d.i.next;
                // Native maps are one per process. Close the old one first.
                d.g = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
                d.g = Duel::game(&root, &map);
                d.c = Console::new(&map, false);
                d.i = Inputs::default();
                d.i.confirm(&mut d.g, next, false);
                d.g.cup_start().unwrap();
            }
            let stray = d.i.stray;
            d.tick();
            let slot = d.i.next - 1;
            if !d.i.stray && d.mine[&slot] != d.theirs[&slot] {
                panic!(
                    "{map}: tick {t} slot {slot}: desktop {:?}, server {:?}, was stray {stray}, after {last:?}",
                    d.mine[&slot], d.theirs[&slot]
                );
            }
        }
        d.agree(&map);
        println!("{map}: {} judged ticks of 6000, 0 different", d.mine.len());
    }

    #[test]
    #[ignore = "needs WOS_CUP_CHECKER, and WOS_CUP_MAPS with the two-stage surf_staged"]
    fn practice_then_restart_races_the_line_the_server_judges() {
        for practice in [
            &[][..],
            &["noclip", "noclip"],
            &["sl_save", "sl_load"],
            &["setpos 0 0 500"],
            &["stage 1"],
        ] {
            let mut d = Duel::new("surf_staged");
            d.c.run("+forward");
            for _ in 0..200 {
                if d.g.course.as_ref().unwrap().attempt().leg().1 >= 2 {
                    break;
                }
                d.tick();
            }
            assert_eq!(d.g.course.as_ref().unwrap().attempt().leg().1, 2);
            for cmd in practice {
                d.run(cmd);
                for _ in 0..8 {
                    d.tick();
                }
            }
            assert_eq!(d.i.stray, !practice.is_empty(), "{practice:?}");
            // R, whatever stage the client thinks it is on.
            d.run(if practice.is_empty() {
                "main"
            } else {
                "restart"
            });
            for _ in 0..180 {
                d.tick();
            }
            d.agree(&format!("{practice:?}"));
            assert_eq!(d.finishes(), 1, "{practice:?}");
            assert!(!d.i.stray);
        }
    }
}
