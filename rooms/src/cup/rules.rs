// SPDX-License-Identifier: GPL-2.0-or-later
//! In-memory referee for cups. The relay timestamps commands. Only cups whose
//! times this server simulated itself reach the lasting results.
//!
//! A place belongs to a person, not to a connection. Losing the connection
//! marks the racer away; the same person connecting again takes the place up
//! where it was. One racer's trouble never ends the tournament for the rest.
use super::{
    ladder::{Racer, Standings},
    record::{Finisher, Ladder, Who},
    *,
};
use crate::{Activity, relay::Identity};
use judge::{FRAME, LIMIT};
use std::{
    collections::HashMap,
    hash::{BuildHasher, RandomState},
    time::{Duration, Instant},
};

const TIERS: u16 = 0x3ff;
const TURN: Duration = Duration::from_secs(20);
const LOAD: Duration = Duration::from_secs(60);
const WARMUP: Duration = Duration::from_secs(120);
const COUNTDOWN: Duration = Duration::from_secs(5);
const RESULTS: Duration = Duration::from_secs(12);
// Allow for differing delivery delays on start and progress/finish. This
// doesn't extend the start window or the simulation time limit.
const SLACK: Duration = Duration::from_millis(500);
// Reports that arrive late over a live connection. QUIC gives up after 6 s.
const LATE: Duration = Duration::from_secs(10);
// A run may lose this much to freezes of the game itself.
const FROZEN: Duration = Duration::from_secs(3);
// How long a last run may stay silent after its time is up.
const TAIL: Duration = Duration::from_secs(4);
// After the buzzer, how long everyone waits for a racer who just dropped.
const DROP: Duration = Duration::from_secs(15);
// Long enough to reboot and start the game again.
const HOLD: Duration = Duration::from_secs(15 * 60);
const VIEWER: Duration = Duration::from_secs(2 * 60);
// The desktop keeps this much of a run to send after reconnecting.
const KEPT: Duration = Duration::from_secs(60);
const HOST: Duration = Duration::from_secs(30);
// The last racer wins when nobody who pressed Leave changes their mind.
const ALONE: Duration = Duration::from_secs(60);
const ALL_LEFT: &str = "Everyone else left. They have a minute to rejoin.";
const FAULTS: u8 = 3;
const WAITS: u8 = 4;
const SWAPS: u8 = 2;

const OTHER_COPY: &str = "Your copy of this map is different. Download it again.";

#[derive(Default)]
pub(crate) struct Referee {
    rooms: Vec<Cup>,
    serial: u32,
    verification: Option<judge::Config>,
    people: HashMap<u32, Identity>,
    // Whether this server can run a map, learned by loading it once.
    checked: HashMap<String, bool>,
    /// Failed once. A busy server deserves a second try before a verdict.
    doubted: Option<String>,
    probe: Option<(String, judge::Judge)>,
    ladder: Option<Ladder>,
    /// Who the lasting results know, and under which name.
    racers: HashMap<u32, (Who, String)>,
}

#[derive(Default)]
struct Cup {
    state: Match,
    deadline: Option<Instant>,
    automatic: Vec<u8>,
    clocks: HashMap<u32, Clock>,
    judges: HashMap<u32, judge::Judge>,
    seats: HashMap<u32, Seat>,
    judged: bool,
    go: Option<Instant>,
    buzzer: Option<Instant>,
    /// Gets the host role back after a reconnect.
    founder: Option<Identity>,
    idle: Option<Instant>,
    waits: u8,
    swaps: u8,
    swap: Option<&'static str>,
    alone: Option<Instant>,
    /// Racers go out in groups. Later is better.
    exits: u16,
    over: bool,
}

/// What belongs to the person rather than to one connection or map.
struct Seat {
    owner: Identity,
    /// Since when the presence is what it is.
    since: Instant,
    faults: u8,
    next: u32,
    other_copy: bool,
    note: &'static str,
    /// Fixed at the first connection that said so, for the whole tournament.
    racer: Option<(Who, String)>,
    /// With which group they went out.
    exit: u16,
    finished: bool,
    place: u8,
    change: Option<i16>,
}

struct Clock {
    epoch: u32,
    build: [u8; 32],
    last_attempt: u32,
    started: Instant,
    /// A start reported after a reconnect happened no earlier than this.
    earliest: Instant,
    seen: Instant,
    outage: Duration,
    /// When the racer came back, and the last report before that.
    gap: Option<(Instant, Instant)>,
}

/// When a report arrived, and when what it describes happened.
struct Stamp {
    arrival: Instant,
    at: Instant,
    earliest: Instant,
    lag: Duration,
}

fn valid_pool(pool: &[Map], tiers: u16) -> bool {
    (1..=16).contains(&pool.len())
        && pool.iter().enumerate().all(|(i, map)| {
            (1..=10).contains(&map.tier)
                && tiers & (1 << (map.tier - 1)) != 0
                && (1..=128).contains(&map.id.len())
                && map.id.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                })
                && pool[..i].iter().all(|other| other.id != map.id)
        })
}

fn shuffle<T>(items: &mut [T]) {
    let random = RandomState::new();
    for i in (1..items.len()).rev() {
        items.swap(i, random.hash_one(i) as usize % (i + 1));
    }
}

impl Referee {
    pub(crate) fn verify(
        &mut self,
        exe: &std::path::Path,
        root: &std::path::Path,
        contract: [u8; 16],
    ) -> crate::Result<()> {
        if !self.rooms.is_empty() {
            return Err("Cannot change verification during competition".into());
        }
        self.verification = Some(judge::Config::new(exe, root, contract)?);
        Ok(())
    }
    pub(crate) fn rank(&mut self, results: &std::path::Path) -> crate::Result<()> {
        self.ladder = Some(Ladder::open(results)?);
        Ok(())
    }
    pub(crate) fn ranked(&self) -> bool {
        self.ladder.is_some()
    }
    /// Who this connection is in the lasting results. A guest proves it with
    /// a key of their own, which says nothing about them to anybody else.
    pub(crate) fn identify(
        &mut self,
        id: u32,
        key: Option<&[u8; 32]>,
        wanted: &str,
    ) -> Result<(), &'static str> {
        let Some(ladder) = &mut self.ladder else {
            return Err("No rankings here");
        };
        let who = match (key, self.racers.get(&id)) {
            (_, Some((who, _))) if !who.is_guest() => return Ok(()),
            (_, Some((who, _))) => who.clone(),
            (Some(key), None) => Who::guest(key),
            (None, None) => return Ok(()),
        };
        let name = ladder
            .alias(&who, wanted)
            .ok_or("That name is taken or not allowed.")?;
        ladder.rename(&who, &name);
        self.note_racer(id, who, name);
        Ok(())
    }
    /// Linked players and invited members are known without any key.
    pub(crate) fn introduce(&mut self, id: u32, identity: &Identity, name: &str) {
        if let Some(ladder) = &mut self.ladder {
            let who = Who::member(identity);
            ladder.rename(&who, name);
            self.note_racer(id, who, name.into());
        }
    }
    fn note_racer(&mut self, id: u32, who: Who, name: String) {
        for seat in self.rooms.iter_mut().filter_map(|c| c.seats.get_mut(&id)) {
            match &mut seat.racer {
                Some((known, shown)) if *known == who => shown.clone_from(&name),
                Some(_) => {}
                empty => *empty = Some((who.clone(), name.clone())),
            }
        }
        self.racers.insert(id, (who, name));
    }

    pub(crate) fn standings(&self, id: u32) -> Standings {
        let Some(ladder) = &self.ladder else {
            return Standings::default();
        };
        let find = |(who, name): &(Who, String)| ladder.find(who, name);
        let racers = self.member(id).map_or_else(Vec::new, |i| {
            let cup = &self.rooms[i];
            let riders = cup.state.riders.iter();
            riders
                .map(|r| {
                    let seat = &cup.seats[&r.id];
                    Racer {
                        id: r.id,
                        entry: seat.racer.as_ref().map(find),
                        place: seat.place,
                        change: seat.change,
                    }
                })
                .collect()
        });
        Standings {
            me: self.racers.get(&id).map(find),
            players: ladder.players(),
            top: ladder.top(),
            racers,
        }
    }

    /// Enter a tournament that just ended into the lasting results.
    fn collect(&mut self, i: usize) {
        let cup = &mut self.rooms[i];
        if !std::mem::take(&mut cup.over) {
            return;
        }
        let racers: Vec<_> = cup.state.riders.iter().filter(|r| r.seated).collect();
        // Still racing at the end is first. Everybody else by when they went.
        let order = |r: &Rider| {
            if r.out {
                cup.seats[&r.id].exit
            } else {
                u16::MAX
            }
        };
        let places: Vec<(u32, u8)> = racers
            .iter()
            .map(|r| {
                let better = racers.iter().filter(|o| order(o) > order(r)).count();
                (r.id, better as u8 + 1)
            })
            .collect();
        // Nobody wins a rating without ever reaching the end of a map.
        let won = places
            .iter()
            .any(|(id, place)| *place == 1 && cup.seats[id].finished);
        let changes = match &mut self.ladder {
            Some(ladder) if cup.judged && won => {
                let field: Vec<_> = places
                    .iter()
                    .map(|(id, place)| {
                        let racer = cup.seats[id].racer.clone();
                        let (who, name) = racer.map_or_else(
                            || (None, cup.state.rider(*id).unwrap().name.clone()),
                            |(who, name)| (Some(who), name),
                        );
                        Finisher {
                            who,
                            name,
                            place: *place,
                        }
                    })
                    .collect();
                ladder.record(&field)
            }
            _ => vec![None; places.len()],
        };
        for ((id, place), change) in places.into_iter().zip(changes) {
            let seat = cup.seats.get_mut(&id).unwrap();
            seat.place = place;
            seat.change = change;
        }
    }
    fn member(&self, id: u32) -> Option<usize> {
        // Someone who left still has a place, but sees the lobby.
        self.rooms.iter().position(|c| {
            c.state
                .rider(id)
                .is_some_and(|r| r.presence != Presence::Left)
        })
    }
    fn owner(&self, id: u32, name: &str) -> Identity {
        self.people
            .get(&id)
            .cloned()
            .unwrap_or_else(|| Identity::Named(name.into()))
    }

    pub(crate) fn follows(&self, viewer: u32, sender: u32) -> bool {
        self.member(viewer)
            .is_some_and(|i| self.rooms[i].state.rider(sender).is_some_and(|r| r.seated))
    }

    pub(crate) fn snapshot(&self, id: u32, now: Instant) -> Snapshot {
        let mut snapshot = Snapshot {
            verified: self.verification.is_some(),
            me: id,
            ..Snapshot::default()
        };
        let owner = self.people.get(&id);
        for cup in &self.rooms {
            let m = &cup.state;
            let racers = cup.racers() as u8;
            let here = m.riders.iter().filter(|r| r.presence == Presence::Here);
            snapshot.list.push(Listing {
                id: m.id,
                host: m.rider(m.host).unwrap().name.clone(),
                phase: m.phase,
                map: m.current().map_or_else(String::new, |map| map.id.clone()),
                racers,
                viewers: here.filter(|r| !r.racing()).count() as u8,
                seat: owner.is_some_and(|o| {
                    cup.place(o).is_some_and(|old| {
                        m.rider(old)
                            .is_some_and(|r| r.presence == Presence::Left && !r.out)
                    })
                }),
            });
            if m.rider(id).is_some_and(|r| r.presence != Presence::Left) {
                let mut room = m.clone();
                if let Some(at) = cup.deadline {
                    room.remaining_ms = at.saturating_duration_since(now).as_millis() as u32;
                }
                snapshot.room = Some(room);
                let seat = &cup.seats[&id];
                snapshot.error = seat.note.into();
                if cup.judged {
                    let judge = cup.judges.get(&id);
                    snapshot.resume = judge.map_or(seat.next, |j| j.next);
                    snapshot.resync = judge.is_some_and(|j| j.waiting);
                } else {
                    snapshot.resume = cup.clocks.get(&id).map_or(0, |c| c.last_attempt);
                }
            }
        }
        snapshot
    }

    /// A new connection. The same person gets their place back by themselves.
    pub(crate) fn arrive(&mut self, id: u32, owner: &Identity, name: &str, now: Instant) {
        self.tick(now);
        self.people.insert(id, owner.clone());
        for cup in &mut self.rooms {
            if let Some(old) = cup.place(owner)
                && cup
                    .state
                    .rider(old)
                    .is_some_and(|r| r.presence == Presence::Away)
            {
                cup.resume(old, id, name, now);
                break;
            }
        }
        if let Some((who, name)) = self.racers.get(&id).cloned() {
            self.note_racer(id, who, name);
        }
    }

    /// The connection is gone, for whatever reason. Nobody is removed for it.
    pub(crate) fn depart(&mut self, id: u32, now: Instant) {
        self.tick(now);
        self.people.remove(&id);
        self.racers.remove(&id);
        if let Some(i) = self.member(id) {
            let cup = &mut self.rooms[i];
            cup.set_presence(id, Presence::Away, now);
            if cup
                .state
                .riders
                .iter()
                .all(|r| r.presence != Presence::Here)
            {
                cup.idle = Some(now);
            }
        }
    }

    /// The operator removed this person from the relay.
    pub(crate) fn expel(&mut self, owner: &Identity, now: Instant) {
        for i in (0..self.rooms.len()).rev() {
            let Some(id) = self.rooms[i].place(owner) else {
                continue;
            };
            let serial = self.rooms[i].state.id;
            // Whoever had to be removed neither wins nor costs anybody points.
            let seat = self.rooms[i].seats.get_mut(&id).unwrap();
            (seat.racer, seat.finished) = (None, false);
            self.remove_member(i, id, now);
            if let Some(cup) = self.rooms.iter_mut().find(|c| c.state.id == serial)
                && let Some(r) = cup.state.riders.iter_mut().find(|r| r.id == id)
            {
                if !std::mem::replace(&mut r.out, true) {
                    cup.exit(&[id]);
                }
                cup.seats.get_mut(&id).unwrap().owner = Identity::Named(String::new());
            }
        }
    }

    /// Places kept for racers who are reconnecting, so that a full lobby still
    /// has room for them.
    pub(crate) fn expected(&self) -> impl Iterator<Item = &Identity> {
        self.rooms
            .iter()
            .filter(|c| !matches!(c.state.phase, Phase::Lobby | Phase::Winner))
            .flat_map(|c| {
                c.state
                    .riders
                    .iter()
                    .filter(|r| r.racing() && r.presence == Presence::Away)
                    .map(|r| &c.seats[&r.id].owner)
            })
    }

    pub(crate) fn act(
        &mut self,
        id: u32,
        name: &str,
        activity: &Activity,
        cmd: Command,
        now: Instant,
    ) -> Result<(), &'static str> {
        self.tick(now);
        if id == 0 {
            return Err("Invalid member");
        }
        let owner = self.owner(id, name);
        let Some(i) = self.member(id) else {
            if cmd.room != 0 || cmd.round != 0 {
                return Err("Room changed");
            }
            match cmd.action {
                Action::Create => {
                    if self.rooms.len() == 16 {
                        // A room with nobody in it gives way to one with somebody.
                        let empty = (0..16)
                            .filter_map(|i| Some((self.rooms[i].idle?, i)))
                            .min()
                            .filter(|(at, _)| now.saturating_duration_since(*at) > KEPT)
                            .ok_or("Too many tournaments")?;
                        self.rooms.remove(empty.1);
                    }
                    self.serial = self.serial.checked_add(1).ok_or("Room IDs exhausted")?;
                    let mut cup = Cup {
                        state: Match {
                            id: self.serial,
                            host: id,
                            seconds: 300,
                            tiers: TIERS,
                            ..Match::default()
                        },
                        judged: self.verification.is_some(),
                        founder: Some(owner.clone()),
                        ..Cup::default()
                    };
                    cup.enter(id, name, owner, now);
                    cup.state.riders[0].seated = true;
                    self.rooms.push(cup);
                }
                Action::Watch(room) => {
                    let cup = self
                        .rooms
                        .iter_mut()
                        .find(|c| c.state.id == room)
                        .ok_or("Room closed")?;
                    if let Some(old) = cup.place(&owner) {
                        cup.resume(old, id, name, now);
                    } else if cup.state.riders.len() == 24 {
                        return Err("Room full");
                    } else {
                        cup.enter(id, name, owner, now);
                    }
                }
                _ => return Err("Join a tournament first"),
            }
            if let Some((who, name)) = self.racers.get(&id).cloned() {
                self.note_racer(id, who, name);
            }
            return Ok(());
        };
        let cup = &self.rooms[i];
        if cmd.room != cup.state.id || cmd.round != cup.state.round {
            return Err("Room or round changed");
        }
        match &cmd.action {
            Action::Leave => {
                self.remove_member(i, id, now);
                return Ok(());
            }
            Action::Start(_)
            | Action::Cancel(_)
            | Action::Progress { .. }
            | Action::Finish { .. }
                if self.verification.is_some() =>
            {
                return Err("Server simulation owns this result");
            }
            // Hold every seat for the whole tournament, not round by round.
            Action::Begin if self.verification.is_some() && cup.state.phase == Phase::Lobby => {
                if cup.state.bad != 0 {
                    return Err("The server does not have every map in this pool. Reroll those.");
                }
                let busy: usize = self
                    .rooms
                    .iter()
                    .filter(|c| !matches!(c.state.phase, Phase::Lobby | Phase::Winner))
                    .map(|c| c.state.riders.iter().filter(|r| r.seated && !r.out).count())
                    .sum();
                if busy + cup.racers() > LIMIT {
                    return Err("The server is judging another tournament. Try again after it.");
                }
            }
            _ => {}
        }
        self.rooms[i].act(id, activity, cmd.action, now)?;
        self.survey(i);
        Ok(())
    }

    /// Mark what this server cannot run while the host can still reroll it.
    fn survey(&mut self, i: usize) {
        let Some(config) = &self.verification else {
            return;
        };
        let m = &mut self.rooms[i].state;
        if matches!(m.phase, Phase::Lobby | Phase::Veto | Phase::Locked) {
            m.bad = 0;
            for (i, map) in m.pool.iter().enumerate() {
                if !config.has(&map.id) || self.checked.get(&map.id) == Some(&false) {
                    m.bad |= 1 << i;
                }
            }
        }
    }

    /// Load each candidate once, one at a time, long before its round.
    fn check_maps(&mut self, now: Instant) {
        let Some(config) = &self.verification else {
            return;
        };
        if let Some((map, judge)) = &mut self.probe {
            let good = match judge.poll(now) {
                Ok(None) => return,
                Ok(Some(_)) => true,
                Err(judge::Fault) => false,
            };
            let map = std::mem::take(map);
            self.probe = None;
            if !good && self.doubted.as_ref() != Some(&map) {
                self.doubted = Some(map);
                return;
            }
            self.checked.insert(map, good);
            if !good {
                for i in 0..self.rooms.len() {
                    self.survey(i);
                }
            }
            return;
        }
        let next = self
            .rooms
            .iter()
            .filter(|c| matches!(c.state.phase, Phase::Lobby | Phase::Veto | Phase::Locked))
            .flat_map(|c| &c.state.pool)
            .find(|m| !self.checked.contains_key(&m.id) && config.has(&m.id));
        if let Some(map) = next
            && let Some(judge) = judge::Judge::spawn(config, &map.id, now)
        {
            self.probe = Some((map.id.clone(), judge));
        }
    }

    // A failed launch returns to setup, but commands queued for the old
    // draft or round zero must never apply to a new one.
    fn reset(&mut self, i: usize, reason: &str) {
        let Some(id) = self.serial.checked_add(1) else {
            self.rooms.remove(i);
            return;
        };
        self.serial = id;
        let old = std::mem::take(&mut self.rooms[i]);
        let (mut m, mut seats) = (old.state, old.seats);
        m.riders.retain(|r| r.presence != Presence::Left);
        seats.retain(|id, _| m.rider(*id).is_some());
        for seat in seats.values_mut() {
            seat.renew();
            seat.exit = 0;
            seat.finished = false;
        }
        for r in &mut m.riders {
            *r = Rider {
                id: r.id,
                name: std::mem::take(&mut r.name),
                seated: r.seated,
                presence: r.presence,
                ..Rider::default()
            };
        }
        self.rooms[i] = Cup {
            state: Match {
                id,
                host: m.host,
                seconds: m.seconds,
                tiers: m.tiers,
                pool: m.pool,
                riders: m.riders,
                note: reason.into(),
                ..Match::default()
            },
            seats,
            judged: old.judged,
            founder: old.founder,
            idle: old.idle,
            ..Cup::default()
        };
        if self.rooms[i].state.riders.is_empty() {
            self.rooms.remove(i);
            return;
        }
        self.rooms[i].appoint(true);
        self.survey(i);
    }

    // An explicit Leave. During a tournament the place stays open until the
    // round is decided; nobody waits for it.
    fn remove_member(&mut self, i: usize, id: u32, now: Instant) {
        let cup = &mut self.rooms[i];
        let early = cup.state.round == 0
            && matches!(
                cup.state.phase,
                Phase::Veto | Phase::Locked | Phase::Loading | Phase::Warmup | Phase::Countdown
            );
        // The others left for good. Leaving too is leaving as the winner.
        if !early
            && !matches!(cup.state.phase, Phase::Lobby | Phase::Winner)
            && cup.racers() == 1
            && cup.state.rider(id).unwrap().racing()
        {
            cup.winner();
            self.collect(i);
        }
        let cup = &mut self.rooms[i];
        let racer = cup.state.rider(id).unwrap().racing();
        let setup = cup.state.phase == Phase::Lobby;
        if cup.founder.as_ref() == Some(&cup.seats[&id].owner) {
            cup.founder = None;
        }
        if racer && !setup && cup.state.phase != Phase::Winner {
            cup.set_presence(id, Presence::Left, now);
            let r = cup.state.riders.iter_mut().find(|r| r.id == id).unwrap();
            Cup::clear(r);
            if let Some(judge) = cup.judges.get_mut(&id) {
                judge.waiting = true;
            }
        } else {
            cup.forget(id);
        }
        if cup
            .state
            .riders
            .iter()
            .all(|r| r.presence == Presence::Left)
        {
            self.rooms.remove(i);
            return;
        }
        cup.appoint(cup.state.host == id);
        if !racer || setup || cup.state.phase == Phase::Winner {
            return;
        }
        match cup.racers() {
            0 => self.reset(i, "No racers left"),
            1 if early => self.reset(i, "Racer left before the start"),
            _ => {
                cup.last_one(now);
                cup.barrier(now);
                cup.check_chases(now);
            }
        }
    }

    pub(crate) fn tick(&mut self, now: Instant) {
        self.check_maps(now);
        for i in (0..self.rooms.len()).rev() {
            let cup = &mut self.rooms[i];
            cup.judged = self.verification.is_some();
            if cup.expired(now) {
                self.rooms.remove(i);
                continue;
            }
            if let Some(config) = &self.verification {
                cup.poll_judges(config, now);
            }
            cup.last_one(now);
            if let Some(reason) = cup.advance(now) {
                self.reset(i, reason);
            } else {
                self.collect(i);
            }
        }
    }
}

impl Seat {
    fn renew(&mut self) {
        self.faults = 0;
        self.next = 0;
        self.other_copy = false;
        self.note = "";
    }
}

impl Cup {
    fn place(&self, owner: &Identity) -> Option<u32> {
        self.seats
            .iter()
            .find(|(_, s)| s.owner == *owner)
            .map(|(id, _)| *id)
    }
    fn enter(&mut self, id: u32, name: &str, owner: Identity, now: Instant) {
        self.state.riders.push(Rider {
            id,
            name: name.into(),
            ..Rider::default()
        });
        self.seats.insert(
            id,
            Seat {
                owner,
                since: now,
                faults: 0,
                next: 0,
                other_copy: false,
                note: "",
                racer: None,
                exit: 0,
                finished: false,
                place: 0,
                change: None,
            },
        );
    }
    fn forget(&mut self, id: u32) {
        self.state.riders.retain(|r| r.id != id);
        self.seats.remove(&id);
        self.clocks.remove(&id);
        self.judges.remove(&id);
    }
    fn set_presence(&mut self, id: u32, presence: Presence, now: Instant) {
        if let Some(r) = self.state.riders.iter_mut().find(|r| r.id == id) {
            r.presence = presence;
            self.seats.get_mut(&id).unwrap().since = now;
        }
    }
    /// Member ids belong to connections. Carry everything over to the new one.
    fn resume(&mut self, old: u32, id: u32, name: &str, now: Instant) {
        let m = &mut self.state;
        let mut seat = self.seats.remove(&old).unwrap();
        seat.since = now;
        if m.host == old || self.founder.as_ref() == Some(&seat.owner) {
            m.host = id;
        }
        self.seats.insert(id, seat);
        let r = m.riders.iter_mut().find(|r| r.id == old).unwrap();
        r.id = id;
        r.name = name.into();
        r.presence = Presence::Here;
        // The game may have been restarted. It says so once the map is up.
        r.loaded = false;
        for turn in &mut m.order {
            if *turn == old {
                *turn = id;
            }
        }
        if let Some(mut clock) = self.clocks.remove(&old) {
            clock.outage += now.saturating_duration_since(clock.seen);
            clock.gap = Some((now, clock.seen));
            self.clocks.insert(id, clock);
        }
        if let Some(judge) = self.judges.remove(&old) {
            self.judges.insert(id, judge);
        }
        self.idle = None;
    }
    fn away(&self, id: u32, now: Instant) -> Duration {
        now.saturating_duration_since(self.seats[&id].since)
    }
    /// Somebody present runs the room while the host is gone.
    fn appoint(&mut self, now: bool) {
        let m = &mut self.state;
        if !now && m.rider(m.host).is_some() {
            return;
        }
        let next = m
            .riders
            .iter()
            .filter(|r| r.presence != Presence::Left)
            .min_by_key(|r| (r.presence != Presence::Here, !r.racing()));
        if let Some(r) = next {
            m.host = r.id;
        }
    }
    /// Someone is competing and connected right now.
    fn anyone(&self) -> bool {
        self.state
            .riders
            .iter()
            .any(|r| r.racing() && r.presence == Presence::Here)
    }
    fn expired(&mut self, now: Instant) -> bool {
        let m = &self.state;
        if m.riders.iter().any(|r| r.presence == Presence::Here) {
            self.idle = None;
        } else {
            let since = *self.idle.get_or_insert(now);
            let hold = if m.phase == Phase::Winner { KEPT } else { HOLD };
            if now.saturating_duration_since(since) > hold {
                return true;
            }
        }
        let gone: Vec<_> = m
            .riders
            .iter()
            .filter(|r| {
                let limit = if r.seated { HOLD } else { VIEWER };
                r.presence == Presence::Away
                    && self.away(r.id, now) > limit
                    && (!r.seated || m.phase == Phase::Lobby)
            })
            .map(|r| r.id)
            .collect();
        for id in gone {
            // An empty room is closed above, never left without a member.
            if self.state.riders.len() > 1 {
                self.forget(id);
            }
        }
        let host = self.state.rider(self.state.host);
        let lost = host.is_none_or(|r| {
            r.presence == Presence::Left
                || (r.presence == Presence::Away && self.away(r.id, now) > HOST)
        });
        if lost
            && (host.is_none()
                || self
                    .state
                    .riders
                    .iter()
                    .any(|r| r.presence == Presence::Here))
        {
            self.appoint(true);
        }
        if self.state.phase == Phase::Race {
            for i in 0..self.state.riders.len() {
                let r = &self.state.riders[i];
                if r.attempt != 0 && r.presence == Presence::Away && self.away(r.id, now) > KEPT {
                    Self::clear(&mut self.state.riders[i]);
                }
            }
        }
        false
    }

    fn note(&mut self, id: u32, note: &'static str) {
        if let Some(seat) = self.seats.get_mut(&id) {
            seat.note = note;
        }
    }

    fn poll_judges(&mut self, config: &judge::Config, now: Instant) {
        if !matches!(
            self.state.phase,
            Phase::Loading | Phase::Warmup | Phase::Countdown | Phase::Race | Phase::LastRun
        ) {
            return;
        }
        for i in 0..self.state.riders.len() {
            let id = self.state.riders[i].id;
            let seat = self.seats.get_mut(&id).unwrap();
            if self.state.riders[i].racing()
                && seat.faults <= FAULTS
                && !self.judges.contains_key(&id)
                && let Some(map) = self.state.current()
                && let Some(mut judge) = judge::Judge::spawn(config, &map.id, now)
            {
                judge.next = seat.next;
                self.judges.insert(id, judge);
            }
            while let Some(worker) = self.judges.get_mut(&id) {
                // Hold post-buzzer commands until every pre-buzzer input has
                // been judged, so worker speed can never decide eligibility.
                if self.state.phase == Phase::Race
                    && self
                        .deadline
                        .is_some_and(|cut| now > cut && !worker.pending_through(cut))
                {
                    break;
                }
                let event = match worker.poll(now) {
                    Ok(Some(event)) => event,
                    Ok(None) => {
                        // What was accepted before the sequence broke still counts.
                        if worker.waiting && worker.drained() {
                            Self::clear(&mut self.state.riders[i]);
                        }
                        break;
                    }
                    Err(judge::Fault) => {
                        self.fault(i);
                        break;
                    }
                };
                match event {
                    judge::Event::Loaded(hash) => {
                        if self.state.build.is_some_and(|h| h != hash) {
                            self.fault(i);
                            break;
                        }
                        self.state.build = Some(hash);
                        self.compare();
                    }
                    judge::Event::Tick {
                        received,
                        slot,
                        phase,
                        elapsed,
                        progress,
                    } => {
                        let at = self.go.unwrap_or(received) + FRAME * slot;
                        self.verified_tick(i, received, at, phase, elapsed, progress);
                    }
                }
            }
            if self.swap.is_some() {
                break;
            }
        }
    }
    /// One racer's world stopped. Start it again; the others race on.
    fn fault(&mut self, i: usize) {
        let id = self.state.riders[i].id;
        let Some(old) = self.judges.remove(&id) else {
            return;
        };
        Self::clear(&mut self.state.riders[i]);
        let seat = self.seats.get_mut(&id).unwrap();
        seat.faults += 1;
        seat.next = old.next;
        if self.state.phase == Phase::Loading {
            let others = self.judges.values().any(|j| j.build.is_some());
            if old.build.is_none() && !others {
                self.swap = Some("the server could not load it");
            }
        } else if seat.faults > FAULTS {
            seat.note = "The server cannot follow your runs this round.";
        } else {
            seat.note = "Run not counted: the server restarted its check. Restart.";
        }
    }
    /// Everyone must race the same file. Tell who has another one.
    fn compare(&mut self) {
        let Some(build) = self.state.build else {
            return;
        };
        for r in &mut self.state.riders {
            if r.loaded && self.clocks.get(&r.id).is_some_and(|c| c.build != build) {
                r.loaded = false;
                let seat = self.seats.get_mut(&r.id).unwrap();
                seat.other_copy = true;
                seat.note = OTHER_COPY;
            }
        }
        self.agree();
    }
    /// Prefer a map that everyone has alike over racing without somebody.
    fn agree(&mut self) {
        if self.state.phase == Phase::Loading
            && self.swaps < SWAPS
            && self.spare().is_some()
            && self
                .state
                .riders
                .iter()
                .any(|r| r.racing() && r.presence == Presence::Here && self.seats[&r.id].other_copy)
        {
            self.swaps += 1;
            self.swap = Some("racers have different copies");
        }
    }
    /// Casual: the file most racers loaded, the host's on a tie.
    fn pin(&mut self) {
        if self.judged || self.state.build.is_some() {
            return;
        }
        let m = &self.state;
        let votes: Vec<_> = m
            .riders
            .iter()
            .filter(|r| r.racing() && r.loaded)
            .map(|r| (self.clocks[&r.id].build, r.id == m.host))
            .collect();
        let best = votes.iter().rev().max_by_key(|(build, _)| {
            let same = votes.iter().filter(|(other, _)| other == build);
            (same.clone().count(), same.clone().any(|(_, host)| *host))
        });
        self.state.build = best.map(|(build, _)| *build);
        self.compare();
    }
    fn followed(&self, id: u32) -> bool {
        !self.judged
            || self.seats[&id].faults > FAULTS
            || self
                .judges
                .get(&id)
                .is_some_and(|j| j.build.is_some() && j.build == self.state.build)
    }
    fn verified_tick(
        &mut self,
        i: usize,
        received: Instant,
        at: Instant,
        phase: u8,
        elapsed: u64,
        progress: Option<u16>,
    ) {
        let r = &self.state.riders[i];
        let id = r.id;
        if !matches!(self.state.phase, Phase::Race | Phase::LastRun)
            || !r.racing()
            || (self.state.phase == Phase::LastRun && !r.chasing)
        {
            return;
        }
        let Some(clock) = self.clocks.get(&id) else {
            return;
        };
        let attempt = r.attempt;
        let action = match phase {
            1 if elapsed == 0 && self.state.phase == Phase::Race => {
                Action::Start(clock.last_attempt + 1)
            }
            1 if elapsed > 0 && attempt != 0 => Action::Progress {
                attempt,
                elapsed,
                progress,
            },
            2 if attempt != 0 => Action::Finish { attempt, elapsed },
            _ if attempt != 0 => Action::Cancel(attempt),
            _ => return,
        };
        let stamp = Stamp {
            arrival: received,
            at,
            earliest: at,
            lag: FROZEN,
        };
        if let Err(reason) = self.attempt(i, action, stamp) {
            Self::clear(&mut self.state.riders[i]);
            self.note(id, reason);
        }
    }
    fn racers(&self) -> usize {
        self.state.riders.iter().filter(|r| r.racing()).count()
    }

    fn phase(&mut self, phase: Phase, deadline: Option<Instant>) {
        self.state.phase = phase;
        self.state.note.clear();
        self.deadline = deadline;
    }

    fn act(
        &mut self,
        id: u32,
        activity: &Activity,
        action: Action,
        now: Instant,
    ) -> Result<(), &'static str> {
        use Action::*;
        let host = id == self.state.host;
        let phase = self.state.phase;
        let racers = self.racers();
        let m = &mut self.state;
        match action {
            Seat(who, seated) if host && phase == Phase::Lobby => {
                let r = m
                    .riders
                    .iter_mut()
                    .find(|r| r.id == who)
                    .ok_or("Member left")?;
                if seated && !r.seated && racers == 8 {
                    return Err("Only eight seats");
                }
                r.seated = seated;
            }
            Configure {
                seconds,
                tiers,
                pool,
            } if host && phase == Phase::Lobby => {
                if !ROUND_SECONDS.contains(&seconds) || tiers == 0 || tiers & !TIERS != 0 {
                    return Err("Choose 3, 5, 7, 10 or 15 minutes and tiers 1–10");
                }
                if !valid_pool(&pool, tiers) {
                    return Err("Choose 1–16 distinct maps in the selected tiers");
                }
                m.seconds = seconds;
                m.tiers = tiers;
                m.pool = pool;
                m.note.clear();
            }
            Begin if host && phase == Phase::Lobby => {
                if racers < 2 || m.pool.len() < racers * 2 {
                    return Err("Need two racers and two maps per racer");
                }
                m.order = m
                    .riders
                    .iter()
                    .filter(|r| r.racing())
                    .map(|r| r.id)
                    .collect();
                shuffle(&mut m.order);
                self.automatic = (0..m.pool.len() as u8).collect();
                shuffle(&mut self.automatic);
                self.phase(Phase::Veto, Some(now + TURN));
            }
            Choose { turn, index } if phase == Phase::Veto => {
                if m.turn() != Some(id) || turn as usize != m.decisions.len() {
                    return Err("Not your turn");
                }
                if index as usize >= m.pool.len() || m.decisions.contains(&index) {
                    return Err("Map unavailable");
                }
                if m.decisions.len() >= m.order.len() && m.bad & (1 << index) != 0 {
                    return Err("The server cannot run that map. Pick another.");
                }
                self.choose(index, now);
            }
            Launch if host && phase == Phase::Locked => self.load(now),
            Loaded
            | Ready
            | Start(_)
            | Cancel(_)
            | Progress { .. }
            | Finish { .. }
            | Inputs { .. } => {
                self.racer_action(id, activity, action, now)?;
            }
            _ => return Err("Not available for your role or phase"),
        }
        Ok(())
    }

    fn racer_action(
        &mut self,
        id: u32,
        activity: &Activity,
        action: Action,
        now: Instant,
    ) -> Result<(), &'static str> {
        use Action::*;
        let m = &mut self.state;
        let i = m
            .riders
            .iter()
            .position(|r| r.id == id && r.racing())
            .ok_or("Racers only")?;
        // A reset can abandon a run even after switching away from the map.
        if !matches!(action, Cancel(_)) {
            if activity.epoch == 0 || m.current().is_none_or(|map| map.id != activity.map) {
                return Err("Load the current tournament map");
            }
            if m.build.is_some_and(|b| b != activity.build) {
                let seat = self.seats.get_mut(&id).unwrap();
                seat.other_copy = true;
                seat.note = OTHER_COPY;
                self.agree();
                return Err(OTHER_COPY);
            }
            if action != Loaded
                && (!m.riders[i].loaded
                    || self
                        .clocks
                        .get(&id)
                        .is_none_or(|c| c.epoch != activity.epoch))
            {
                return Err("Map load changed");
            }
        }
        if let Some(clock) = self.clocks.get_mut(&id) {
            clock.seen = now;
        }
        match action {
            // Also after the others started: the place was kept.
            Loaded
                if matches!(
                    m.phase,
                    Phase::Loading
                        | Phase::Warmup
                        | Phase::Countdown
                        | Phase::Race
                        | Phase::LastRun
                ) =>
            {
                m.riders[i].loaded = true;
                let seat = self.seats.get_mut(&id).unwrap();
                if std::mem::take(&mut seat.other_copy) {
                    seat.note = "";
                }
                let clock = self.clocks.entry(id).or_insert(Clock {
                    epoch: 0,
                    build: [0; 32],
                    last_attempt: 0,
                    started: now,
                    earliest: now,
                    seen: now,
                    outage: Duration::ZERO,
                    gap: None,
                });
                clock.epoch = activity.epoch;
                clock.build = activity.build;
                self.barrier(now);
            }
            Ready if m.phase == Phase::Warmup => {
                m.riders[i].ready = true;
                self.barrier(now);
            }
            Inputs { first, data } => {
                // Some are always still on their way when a round closes.
                if !(m.phase == Phase::Race || (m.phase == Phase::LastRun && m.riders[i].chasing)) {
                    return Ok(());
                }
                if self.seats[&id].faults > FAULTS {
                    return Ok(());
                }
                let go = self.go.ok_or("Waiting for GO")?;
                let clock = self.clocks.get_mut(&id).unwrap();
                let judge = self.judges.get_mut(&id).ok_or("No server simulation")?;
                match judge.push(go, now, first, data, LATE + clock.outage) {
                    Ok(late) if late < Duration::from_secs(1) => clock.outage = Duration::ZERO,
                    Ok(_) => {}
                    Err(reason) => self.note(id, reason),
                }
            }
            _ if matches!(m.phase, Phase::Race | Phase::LastRun) => {
                let clock = self.clocks.get(&id).ok_or("Not loaded")?;
                // Queued while disconnected, all delivered at once.
                let earliest = clock
                    .gap
                    .filter(|(back, _)| now.saturating_duration_since(*back) < LATE / 2)
                    .map_or(now, |(_, seen)| seen);
                let stamp = Stamp {
                    arrival: now,
                    at: now,
                    earliest,
                    lag: LATE + clock.outage,
                };
                self.attempt(i, action, stamp)?;
                self.check_chases(now);
            }
            _ => return Err("Not available in this phase"),
        }
        Ok(())
    }

    fn choose(&mut self, index: u8, now: Instant) {
        let m = &mut self.state;
        m.decisions.push(index);
        let Some(next) = m.turn() else {
            m.schedule = m.decisions[m.order.len()..].to_vec();
            shuffle(&mut m.schedule);
            self.phase(Phase::Locked, None);
            return;
        };
        // Nobody waits for the turn of someone who left.
        let left = m.rider(next).is_none_or(|r| r.presence == Presence::Left);
        self.phase(Phase::Veto, Some(if left { now } else { now + TURN }));
    }

    fn load(&mut self, now: Instant) {
        self.go = None;
        self.buzzer = None;
        self.waits = 0;
        self.swap = None;
        self.judges.clear();
        self.clocks.clear();
        self.state.build = None;
        for r in &mut self.state.riders {
            r.loaded = false;
            r.ready = false;
            r.best = 0;
        }
        for seat in self.seats.values_mut() {
            seat.renew();
        }
        self.phase(Phase::Loading, Some(now + LOAD));
        if self
            .state
            .schedule
            .get(self.state.round as usize)
            .is_some_and(|i| self.state.bad & (1 << i) != 0)
        {
            self.swap = Some("the server cannot run it");
        }
    }

    /// An unused pool map, one nobody banned if possible.
    fn spare(&self) -> Option<u8> {
        let m = &self.state;
        self.automatic
            .iter()
            .copied()
            .filter(|i| m.bad & (1 << i) == 0 && !m.schedule.contains(i))
            .min_by_key(|i| m.decisions.contains(i))
    }

    /// This round's map cannot be raced. Race another one instead.
    fn replace(&mut self, now: Instant, why: &str) -> Option<&'static str> {
        let round = self.state.round as usize;
        let old = self.state.schedule[round];
        self.state.bad |= 1 << old;
        let name = self.state.pool[old as usize].id.clone();
        if let Some(next) = self.spare() {
            self.state.schedule[round] = next;
        } else {
            self.state.schedule.remove(round);
        }
        let Some(next) = self.state.current().map(|m| m.id.clone()) else {
            if round == 0 {
                return Some("None of these maps could be loaded. Choose others.");
            }
            self.winner();
            self.state.note = format!("No more maps could be loaded. {}", self.state.note);
            return None;
        };
        self.load(now);
        self.state.note = format!("{name}: {why}. Racing {next} instead.");
        None
    }

    fn barrier(&mut self, now: Instant) {
        let mut racers = self.state.riders.iter().filter(|r| r.racing());
        let here = |r: &Rider| r.loaded && r.presence == Presence::Here && self.followed(r.id);
        match self.state.phase {
            Phase::Loading if racers.all(here) => self.warmup(now),
            Phase::Warmup if racers.all(|r| r.ready && here(r)) => {
                self.phase(Phase::Countdown, Some(now + COUNTDOWN))
            }
            _ => (),
        }
    }
    fn warmup(&mut self, at: Instant) {
        self.pin();
        if self.swap.is_none() {
            self.phase(Phase::Warmup, Some(at + WARMUP));
        }
    }

    // Use the scheduled instant, not the polling instant, to avoid drifting
    // the shared GO/cutoff if a tick is delayed or skips several transitions.
    fn advance(&mut self, now: Instant) -> Option<&'static str> {
        self.barrier(now);
        loop {
            if self.state.phase == Phase::Loading
                && let Some(why) = self.swap.take()
            {
                if let Some(end) = self.replace(now, why) {
                    return Some(end);
                }
                continue;
            }
            let Some(at) = self.deadline else { break };
            if self.state.phase == Phase::LastRun {
                self.check_chases(now);
                if self.state.phase == Phase::LastRun {
                    break;
                }
                continue;
            }
            if now < at || (self.state.phase == Phase::Race && now == at) {
                break;
            }
            let over =
                self.racers() <= 1 || self.state.round as usize + 1 >= self.state.schedule.len();
            match self.state.phase {
                Phase::Veto => {
                    let usable = |i: &&u8| !self.state.decisions.contains(i);
                    let index = self
                        .automatic
                        .iter()
                        .filter(usable)
                        .min_by_key(|i| {
                            // Ban what the server lacks, never pick it.
                            let bad = self.state.bad & (1 << **i) != 0;
                            bad != (self.state.decisions.len() < self.state.order.len())
                        })
                        .unwrap();
                    self.choose(*index, at);
                    self.state.note = "Automatic map choice".into();
                }
                // Every racer is offline, perhaps because this server was.
                Phase::Loading | Phase::Warmup | Phase::Results
                    if !self.anyone() && !(self.state.phase == Phase::Results && over) =>
                {
                    self.deadline = Some(
                        now + match self.state.phase {
                            Phase::Loading => LOAD,
                            Phase::Warmup => WARMUP,
                            _ => RESULTS,
                        },
                    );
                    self.state.note = "Waiting for racers to reconnect".into();
                    break;
                }
                // Late racers can still load and join during the round.
                Phase::Loading
                    if self.state.riders.iter().any(|r| {
                        r.racing()
                            && r.loaded
                            && r.presence == Presence::Here
                            && self.followed(r.id)
                    }) =>
                {
                    self.warmup(at)
                }
                Phase::Loading if self.waits < WAITS => {
                    self.waits += 1;
                    self.deadline = Some(at + LOAD);
                    self.state.note = "Waiting for the map to load".into();
                }
                Phase::Loading => self.swap = Some("nobody could load it in time"),
                Phase::Warmup => self.phase(Phase::Countdown, Some(at + COUNTDOWN)),
                Phase::Countdown => {
                    self.go = Some(at);
                    self.phase(
                        Phase::Race,
                        Some(at + Duration::from_secs(self.state.seconds.into())),
                    )
                }
                Phase::Race if self.judges.values().any(|j| j.pending_through(at)) => break,
                Phase::Race => self.freeze(at),
                Phase::Results if over => self.winner(),
                Phase::Results => {
                    self.state.round += 1;
                    self.swaps = 0;
                    self.load(at);
                }
                _ => break,
            }
        }
        None
    }

    fn clear(r: &mut Rider) {
        r.attempt = 0;
        r.elapsed = 0;
        r.progress = None;
        r.chasing = false;
        r.target = 0;
    }

    fn attempt(&mut self, i: usize, action: Action, stamp: Stamp) -> Result<(), &'static str> {
        use Action::*;
        let m = &mut self.state;
        let r = &mut m.riders[i];
        let c = self.clocks.get_mut(&r.id).ok_or("Not loaded")?;
        match action {
            Start(n)
                if m.phase == Phase::Race
                    && stamp.arrival < self.deadline.unwrap()
                    && n > c.last_attempt =>
            {
                Self::clear(r);
                c.last_attempt = n;
                c.started = stamp.at;
                c.earliest = stamp.earliest;
                c.outage = Duration::ZERO;
                r.attempt = n;
                self.seats.get_mut(&r.id).unwrap().note = "";
            }
            Cancel(n) if n != 0 && n == r.attempt => Self::clear(r),
            Progress {
                attempt, elapsed, ..
            }
            | Finish { attempt, elapsed }
                if attempt != 0 && attempt == r.attempt =>
            {
                let sim = Duration::from_micros(elapsed);
                let limit = limit_us(m.seconds, r);
                if elapsed < r.elapsed
                    || sim > stamp.at.saturating_duration_since(c.earliest) + SLACK
                {
                    return Err("Invalid elapsed time");
                }
                if stamp.at.saturating_duration_since(c.started) > sim + stamp.lag + SLACK {
                    return Err("Run not counted: the game froze for too long. Restart.");
                }
                if let Progress { progress, .. } = action {
                    if progress.is_some_and(|p| p > 1000) {
                        return Err("Invalid progress");
                    }
                    r.elapsed = elapsed;
                    r.progress = progress;
                    // A sampled running clock can skip past the target.
                    if elapsed >= limit {
                        Self::clear(r);
                    }
                } else {
                    if elapsed == 0 || elapsed > limit {
                        return Err("Finish outside the allowed time");
                    }
                    if r.best == 0 || elapsed < r.best {
                        r.best = elapsed;
                    }
                    self.seats.get_mut(&r.id).unwrap().finished = true;
                    Self::clear(r);
                }
            }
            _ => return Err("Attempt not eligible"),
        }
        Ok(())
    }

    fn last_one(&mut self, now: Instant) {
        let m = &mut self.state;
        let started = match m.phase {
            Phase::Race | Phase::LastRun => true,
            Phase::Loading | Phase::Warmup | Phase::Countdown => m.round > 0,
            _ => false,
        };
        if !started || m.riders.iter().filter(|r| r.racing()).count() > 1 {
            if self.alone.take().is_some() && m.note == ALL_LEFT {
                m.note.clear();
            }
            return;
        }
        let may_return = m
            .riders
            .iter()
            .any(|r| r.seated && !r.out && r.presence == Presence::Left);
        let since = *self.alone.get_or_insert(now);
        if may_return && now.saturating_duration_since(since) < ALONE {
            m.note = ALL_LEFT.into();
        } else {
            self.winner();
        }
    }
    fn freeze(&mut self, at: Instant) {
        let times: Vec<_> = self
            .state
            .riders
            .iter()
            .filter(|r| r.racing())
            .map(|r| (r.id, r.best))
            .collect();
        let dnfs = times.iter().filter(|(_, t)| *t == 0).count();
        for r in &mut self.state.riders {
            if r.attempt == 0 {
                continue;
            }
            if r.best == 0 && dnfs > 1 {
                r.target = 0; // Any finish beats another DNF.
            } else if let Some(target) = times
                .iter()
                .filter(|(id, t)| *id != r.id && *t > 0 && (r.best == 0 || *t <= r.best))
                .map(|(_, t)| *t)
                .max()
            {
                r.target = target;
            } else {
                Self::clear(r);
                continue;
            }
            r.chasing = r.elapsed < limit_us(self.state.seconds, r);
            if !r.chasing {
                Self::clear(r);
            }
        }
        self.buzzer = Some(at);
        self.phase(Phase::LastRun, Some(at));
        self.check_chases(at);
    }

    // Every ticket keeps its original target and start instant. When one
    // ends, the room clock follows the longest remaining ticket, not a new
    // overtime interval. No standings change until the last one is closed.
    fn check_chases(&mut self, now: Instant) {
        if self.state.phase != Phase::LastRun {
            return;
        }
        let buzzer = self.buzzer.unwrap_or(now);
        let mut latest = None;
        for r in &mut self.state.riders {
            if r.chasing {
                let since = self.seats[&r.id].since;
                let end = if r.presence == Presence::Here {
                    // Someone who just came back is still sending the rest.
                    (self.clocks[&r.id].started
                        + Duration::from_micros(limit_us(self.state.seconds, r))
                        + TAIL)
                        .max(since + TAIL)
                } else {
                    since.max(buzzer) + DROP
                };
                if now > end
                    && !self
                        .judges
                        .get(&r.id)
                        .is_some_and(|j| j.pending_through(end))
                {
                    Self::clear(r);
                } else {
                    latest = latest.max(Some(end));
                }
            }
        }
        if latest.is_some() {
            self.deadline = latest;
        } else {
            self.settle(now.min(self.deadline.unwrap()));
        }
    }

    fn settle(&mut self, now: Instant) {
        self.judges.clear();
        self.close_places();
        let mut times = self
            .state
            .riders
            .iter()
            .filter(|r| r.racing())
            .map(|r| r.best);
        let worst = times.clone().max().unwrap_or(0);
        let dnf = times.any(|t| t == 0);
        let losing_time = if dnf { 0 } else { worst };
        if self
            .state
            .riders
            .iter()
            .any(|r| r.racing() && r.best != losing_time)
        {
            let mut lost = vec![];
            for r in &mut self.state.riders {
                if r.racing() && r.best == losing_time {
                    r.out = true;
                    lost.push(r.id);
                }
            }
            self.exit(&lost);
        }
        self.phase(Phase::Results, Some(now + RESULTS));
    }

    /// The round is decided. Whoever chose to leave can only watch now.
    fn close_places(&mut self) {
        let mut gone = vec![];
        for r in &mut self.state.riders {
            if r.seated && !r.out && r.presence == Presence::Left {
                r.out = true;
                gone.push(r.id);
            }
        }
        self.exit(&gone);
    }
    fn exit(&mut self, group: &[u32]) {
        self.exits += 1;
        for id in group {
            self.seats.get_mut(id).unwrap().exit = self.exits;
        }
    }

    fn winner(&mut self) {
        self.judges.clear();
        self.close_places();
        let here = self.anyone();
        let mut absent = vec![];
        for r in &mut self.state.riders {
            Self::clear(r);
            // Nobody shares first place without being there or setting a time.
            if here && r.racing() && r.presence == Presence::Away && r.best == 0 {
                r.out = true;
                absent.push(r.id);
            }
        }
        self.exit(&absent);
        self.over = true;
        self.phase(Phase::Winner, None);
        if self.racers() > 1 {
            self.state.note = "Shared first place".into();
        }
    }
}

fn limit_us(seconds: u16, r: &Rider) -> u64 {
    if r.target == 0 {
        u64::from(seconds) * 1_000_000
    } else {
        r.target
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, *};

    struct Session {
        referee: Referee,
        now: Instant,
    }
    impl Drop for Session {
        fn drop(&mut self) {
            if let Some(config) = self.referee.verification.take() {
                self.referee.rooms.clear();
                let _ = std::fs::remove_dir_all(&config.maps);
            }
        }
    }

    fn maps(n: u8) -> Vec<Map> {
        (0..n)
            .map(|i| Map {
                id: format!("surf_{i}-a"),
                tier: 1,
            })
            .collect()
    }

    fn finish(attempt: u32, elapsed: u64) -> Action {
        Finish { attempt, elapsed }
    }

    impl Session {
        fn lobby(n: u32) -> Self {
            let mut s = Self {
                referee: Referee::default(),
                now: Instant::now(),
            };
            s.send(1, Create);
            for id in 2..=n {
                s.send(id, Watch(1));
                s.send(1, Seat(id, true));
            }
            s
        }

        fn loading(n: u32) -> Self {
            let mut s = Self::lobby(n);
            s.send(
                1,
                Configure {
                    seconds: 180,
                    tiers: 1,
                    pool: maps(2 * n as u8),
                },
            );
            s.send(1, Begin);
            s.wait(TURN * (2 * n));
            s.send(1, Launch);
            s
        }

        fn racing(n: u32) -> Self {
            let mut s = Self::loading(n);
            s.go();
            s
        }

        fn go(&mut self) {
            let room = self.room();
            for action in [Loaded, Ready] {
                for r in room.riders.iter().filter(|r| r.racing()) {
                    self.send(r.id, action.clone());
                }
            }
            self.wait(COUNTDOWN);
            assert_eq!(self.room().phase, Phase::Race);
        }

        fn wait(&mut self, duration: Duration) {
            self.now += duration;
            self.referee.tick(self.now);
        }

        fn ms(&mut self, ms: u64) {
            self.wait(Duration::from_millis(ms));
        }

        fn room(&self) -> Match {
            self.referee.snapshot(1, self.now).room.unwrap()
        }

        fn who(id: u32) -> Identity {
            Identity::Named(format!("r{}", id % 50))
        }
        fn drop(&mut self, id: u32) {
            self.referee.depart(id, self.now);
        }
        /// The same person on a new connection, as `new` = old + 50.
        fn back(&mut self, old: u32, new: u32) {
            assert_eq!(old % 50, new % 50);
            self.referee
                .arrive(new, &Self::who(new), &format!("r{}", new % 50), self.now);
        }
        fn room_of(&self, id: u32) -> Match {
            self.referee.snapshot(id, self.now).room.unwrap()
        }

        fn activity(&self, id: u32) -> Activity {
            Activity {
                map: self
                    .referee
                    .snapshot(id, self.now)
                    .room
                    .and_then(|m| m.current().map(|map| map.id.clone()))
                    .unwrap_or_default(),
                build: [7; 32],
                epoch: id,
                ..Activity::default()
            }
        }

        fn act(
            &mut self,
            id: u32,
            action: Action,
            activity: &Activity,
        ) -> Result<(), &'static str> {
            let cmd = self.referee.snapshot(id, self.now).command(action);
            self.referee
                .act(id, &format!("r{}", id % 50), activity, cmd, self.now)
        }

        #[track_caller]
        fn send(&mut self, id: u32, action: Action) {
            self.act(id, action, &self.activity(id)).unwrap();
        }

        #[track_caller]
        fn reject(&mut self, id: u32, action: Action) {
            let before = self.referee.snapshot(id, self.now);
            assert!(self.act(id, action, &self.activity(id)).is_err());
            assert_eq!(self.referee.snapshot(id, self.now), before);
        }
    }

    #[test]
    fn verified_refuses_claims_and_only_accepts_worker_edges() {
        let mut s = Session::racing(2);
        s.referee.verification = Some(stand_in("claims", &files(0..4)));
        s.drain(1);
        assert!(s.referee.snapshot(1, s.now).verified);
        s.reject(1, Start(1));
        s.reject(1, finish(1, 1));
        s.reject(
            1,
            Progress {
                attempt: 1,
                elapsed: 0,
                progress: Some(1000),
            },
        );
        let cup = &mut s.referee.rooms[0];
        cup.verified_tick(0, s.now, s.now, 1, 0, None);
        let end = s.now + Duration::from_millis(30);
        cup.verified_tick(0, end, end, 2, 30_000, None);
        assert_eq!(s.room().rider(1).unwrap().best, 30_000);
        s.reject(1, finish(2, 1));
    }

    #[test]
    fn bounded_membership_and_host_only_settings() {
        let mut s = Session::lobby(8);
        for id in 9..=24 {
            s.send(id, Watch(1));
        }
        s.reject(25, Watch(1));
        s.reject(1, Seat(9, true));
        s.reject(9, Seat(1, false));
        s.reject(2, Begin);
        for id in 25..40 {
            s.send(id, Create);
        }
        s.reject(40, Create);
        s.reject(25, Watch(1));
        assert!(s.referee.follows(9, 1));
        assert!(!s.referee.follows(1, 9));
        assert!(!s.referee.follows(25, 1));
        let snapshot = s.referee.snapshot(40, s.now);
        assert_eq!((snapshot.me, snapshot.list.len()), (40, 16));
        assert!(snapshot.room.is_none() && snapshot.error.is_empty());
        assert_eq!((snapshot.list[0].racers, snapshot.list[0].viewers), (8, 16));
        s.send(25, Leave);
        s.send(40, Create);
        s.reject(
            2,
            Configure {
                seconds: 180,
                tiers: 1,
                pool: maps(16),
            },
        );
        s.send(
            1,
            Configure {
                seconds: 180,
                tiers: 1,
                pool: maps(15),
            },
        );
        s.reject(1, Begin);
        s.send(
            1,
            Configure {
                seconds: 900,
                tiers: 1,
                pool: maps(16),
            },
        );
        s.send(1, Begin);
        s.reject(1, Seat(1, false));
        s.wait(TURN * 16);
        assert_eq!(s.room().schedule.len(), 8);
    }

    #[test]
    fn configure_validates_entire_pool_before_mutating() {
        let mut s = Session::lobby(1);
        for (seconds, tiers, pool) in [
            (59, 1, maps(1)),
            (901, 1, maps(1)),
            (60, 1, maps(1)),
            (330, 1, maps(1)),
            (899, 1, maps(1)),
            (180, 0, maps(1)),
            (180, 2, maps(1)),
            (180, 1025, maps(1)),
            (180, 1, maps(0)),
            (180, 1, maps(17)),
            (180, 1, [maps(1), maps(1)].concat()),
        ] {
            s.reject(
                1,
                Configure {
                    seconds,
                    tiers,
                    pool,
                },
            );
        }
        for (id, tier) in [
            ("A", 1),
            ("../a", 1),
            ("", 1),
            (&"x".repeat(129), 1),
            ("a", 0),
            ("a", 11),
            ("a", 255),
        ] {
            s.reject(
                1,
                Configure {
                    seconds: 180,
                    tiers: TIERS,
                    pool: vec![Map {
                        id: id.into(),
                        tier,
                    }],
                },
            );
        }
        let mut pool = maps(4);
        pool[0].tier = 10;
        s.send(
            1,
            Configure {
                seconds: 300,
                tiers: 513,
                pool,
            },
        );
        s.reject(1, Begin);
    }

    #[test]
    fn snake_veto_rejects_stale_turn_and_shuffles_only_picks() {
        let mut s = Session::lobby(2);
        s.send(
            1,
            Configure {
                seconds: 420,
                tiers: 1,
                pool: maps(7),
            },
        );
        s.send(1, Begin);
        let order = s.room().order;
        let (a, b) = (order[0], order[1]);
        s.reject(b, Choose { turn: 0, index: 2 });
        s.reject(a, Choose { turn: 0, index: 7 });
        s.send(a, Choose { turn: 0, index: 2 });
        s.reject(b, Choose { turn: 1, index: 2 });
        s.send(b, Choose { turn: 1, index: 4 });
        assert_eq!(s.room().turn(), Some(b));
        s.reject(b, Choose { turn: 1, index: 3 });
        s.send(b, Choose { turn: 2, index: 3 });
        assert_eq!(s.room().turn(), Some(a));
        s.wait(TURN);
        let m = s.room();
        assert_eq!(m.phase, Phase::Locked);
        assert_eq!(m.schedule.len(), 2);
        assert!(m.schedule.contains(&3) && m.schedule.contains(&m.decisions[3]));
        assert!(![2, 3, 4].contains(&m.decisions[3]));
        s.reject(2, Launch);
        s.reject(1, Begin);
        s.send(1, Launch);
        assert_eq!(s.room().schedule, m.schedule);
    }

    #[test]
    fn load_and_ready_are_racer_only_and_check_map_build_and_epoch() {
        let mut s = Session::loading(2);
        s.send(3, Watch(1));
        s.reject(3, Loaded);
        let mut a = s.activity(1);
        a.epoch = 0;
        assert!(s.act(1, Loaded, &a).is_err());
        a.epoch = 1;
        a.map.push('x');
        assert!(s.act(1, Loaded, &a).is_err());
        s.send(1, Loaded);
        s.reject(1, Ready);
        s.send(2, Loaded);
        assert_eq!(s.room().phase, Phase::Warmup);
        s.reject(3, Ready);
        s.send(1, Ready);
        s.send(1, Ready);
        let mut stale = s.activity(2);
        stale.epoch += 1;
        assert!(s.act(2, Ready, &stale).is_err());
        s.wait(WARMUP);
        assert_eq!(s.room().phase, Phase::Countdown);
        s.reject(1, Start(1));
        s.ms(5_123);
        assert_eq!(s.room().remaining_ms, 179_877);
        s.reject(3, Start(1));
        assert!(s.act(2, Start(1), &stale).is_err());
        s.send(2, Start(1));
        assert!(s.act(2, finish(1, 12), &stale).is_err());
    }

    #[test]
    fn leaving_a_duel_before_go_returns_to_setup_and_invalidates_queued_commands() {
        let mut s = Session::loading(2);
        s.send(1, Loaded);
        let old = s.referee.snapshot(1, s.now).command(Begin);
        s.send(2, Leave);
        assert_eq!(s.room().phase, Phase::Lobby);
        assert!(s.room().build.is_none() && s.room().schedule.is_empty());
        assert!(
            s.referee
                .act(1, "r1", &Activity::default(), old, s.now)
                .is_err()
        );
        assert_eq!(s.room().riders.len(), 1);
        s.send(1, Leave);
        assert!(s.referee.snapshot(1, s.now).list.is_empty());
    }

    #[test]
    fn slow_loading_delays_or_skips_a_map_but_never_ends_the_tournament() {
        // One racer is ready: the other can still join while the round runs.
        let mut s = Session::loading(2);
        s.send(1, Loaded);
        s.wait(LOAD);
        assert_eq!(s.room().phase, Phase::Warmup);
        s.wait(WARMUP + COUNTDOWN);
        assert_eq!(s.room().phase, Phase::Race);
        s.reject(2, Start(1));
        s.send(2, Loaded);
        s.send(2, Start(1));
        // Nobody is ready: wait much longer, then race another map.
        let mut s = Session::loading(2);
        let first = s.room().current().cloned();
        s.wait(LOAD * u32::from(WAITS));
        assert_eq!(
            (s.room().phase, s.room().current().cloned()),
            (Phase::Loading, first.clone())
        );
        s.wait(LOAD);
        assert_eq!(s.room().phase, Phase::Loading);
        assert_ne!(s.room().current().cloned(), first);
        assert!(s.room().note.contains("instead"));
        s.go();
        assert_eq!(s.room().round, 0);
    }

    #[test]
    fn monotone_attempts_bounded_progress_and_inclusive_finish() {
        let mut s = Session::racing(2);
        s.reject(1, Start(0));
        s.send(1, Start(1));
        s.send(1, Cancel(1));
        s.reject(1, Start(1));
        s.send(1, Start(2));
        s.send(1, Start(3));
        s.reject(1, Cancel(2));
        s.reject(1, finish(2, 1));
        s.reject(1, finish(3, 0));
        s.reject(1, finish(3, u64::MAX));
        s.ms(250);
        let progress = |elapsed, p| Progress {
            attempt: 3,
            elapsed,
            progress: Some(p),
        };
        s.reject(1, progress(250_000, 1001));
        s.send(1, progress(250_000, 700));
        s.reject(1, progress(249_999, 999));
        s.reject(1, finish(3, 249_999));
        s.ms(179_750);
        s.reject(2, Start(1));
        s.reject(1, finish(3, 180_000_001));
        s.send(1, finish(3, 180_000_000));
        s.reject(1, finish(3, 180_000_000));
        s.ms(1);
        assert_eq!(s.room().phase, Phase::Results);
        assert!(s.room().rider(2).unwrap().out);
    }

    #[test]
    fn comeback_at_zero_freezes_the_leader_and_only_the_registered_chaser() {
        let mut s = Session::racing(2);
        s.send(1, Start(1));
        s.send(2, Start(1));
        s.ms(46_800);
        s.send(2, finish(1, 46_800_000));
        s.ms(1_320);
        s.send(1, finish(1, 48_120_000));
        s.ms(88_680);
        s.send(1, Start(2));
        s.send(2, Start(2));
        s.ms(43_200);
        s.send(
            1,
            Progress {
                attempt: 2,
                elapsed: 43_200_000,
                progress: None,
            },
        );
        s.ms(1);
        let m = s.room();
        assert_eq!(m.phase, Phase::LastRun);
        assert_eq!(m.rider(1).unwrap().target, 46_800_000);
        assert!(!m.rider(2).unwrap().chasing);
        s.send(3, Watch(1));
        s.reject(1, Seat(3, true));
        s.reject(1, Start(3));
        s.reject(2, finish(2, 43_200_000));
        s.ms(2_909);
        s.send(1, finish(2, 46_110_000));
        assert_eq!(s.room().phase, Phase::Results);
        assert!(s.room().rider(2).unwrap().out);
        assert_eq!(s.room().rider(1).unwrap().best, 46_110_000);
        s.wait(RESULTS);
        assert_eq!(s.room().phase, Phase::Winner);
    }

    #[test]
    fn simultaneous_last_runs_keep_frozen_targets_and_exact_tied_slowest_drop() {
        let mut s = Session::racing(3);
        for i in 1..=3 {
            s.send(i, Start(1));
        }
        for i in 1..=3 {
            s.ms(1000);
            s.send(i, finish(1, i as u64 * 1_000_000));
        }
        s.ms(176_500);
        s.send(2, Start(2));
        s.send(3, Start(2));
        s.ms(501);
        let m = s.room();
        assert_eq!(m.rider(2).unwrap().target, 1_000_000);
        assert_eq!(m.rider(3).unwrap().target, 2_000_000);
        s.ms(499);
        s.reject(2, finish(2, 1_000_001));
        s.send(2, finish(2, 999_999));
        assert_eq!(s.room().phase, Phase::LastRun);
        assert_eq!(s.room().rider(3).unwrap().target, 2_000_000);
        s.send(3, finish(2, 1_000_000));
        let m = s.room();
        assert!(m.rider(1).unwrap().out && m.rider(3).unwrap().out);
        assert!(!m.rider(2).unwrap().out);
    }

    #[test]
    fn lone_dnf_and_tied_leaders_chase_until_their_clocks_run_out() {
        let mut s = Session::racing(3);
        s.send(1, Start(1));
        s.send(2, Start(1));
        s.ms(2_000);
        s.send(1, finish(1, 2_000_000));
        s.send(2, finish(1, 2_000_000));
        s.ms(177_000);
        for id in 1..=3 {
            s.send(id, Start(2));
        }
        s.ms(1_001);
        let m = s.room();
        assert!(m.riders.iter().all(|r| r.chasing && r.target == 2_000_000));
        s.send(2, Cancel(2));
        s.ms(1_000);
        s.send(
            3,
            Progress {
                attempt: 2,
                elapsed: 2_001_000,
                progress: None,
            },
        );
        assert!(!s.room().rider(3).unwrap().chasing);
        assert_eq!(s.room().phase, Phase::LastRun);
        s.wait(TAIL);
        assert_eq!(s.room().phase, Phase::Results);
        assert!(s.room().rider(3).unwrap().out);
        s.reject(1, finish(2, 2_000_000));
    }

    #[test]
    fn leaving_can_be_undone_until_the_round_is_decided() {
        let mut s = Session::racing(4);
        s.send(2, Start(1));
        s.ms(1_000);
        s.send(2, finish(1, 1_000_000));
        s.send(3, Start(1));
        s.ms(1_000);
        s.send(3, finish(1, 1_000_000));
        s.drop(2);
        s.drop(4);
        s.back(2, 52);
        s.back(4, 54);
        s.send(52, Leave);
        s.send(54, Leave);
        let view = s.referee.snapshot(52, s.now);
        assert!(view.room.is_none() && view.list[0].seat);
        // Nobody waits for them, and the host cannot give the place away.
        s.send(9, Watch(1));
        assert!(!s.referee.snapshot(9, s.now).list[0].seat);
        s.reject(1, Seat(9, true));
        s.send(52, Watch(1));
        s.send(52, Loaded);
        assert_eq!(s.room().rider(52).unwrap().best, 1_000_000);
        s.send(52, Start(2));
        s.send(52, Cancel(2));
        s.ms(178_001);
        assert_eq!(s.room().phase, Phase::Results);
        assert!(s.room().rider(54).unwrap().out && !s.room().rider(52).unwrap().out);
        // Too late now: back as a viewer, still on the scoreboard.
        s.send(54, Watch(1));
        assert!(s.room().rider(54).unwrap().out);
        s.wait(RESULTS);
        s.reject(54, Loaded);
        s.send(52, Loaded);
        s.send(3, Loaded);
        assert_eq!(s.room().phase, Phase::Warmup);
    }

    #[test]
    fn leaving_a_duel_by_mistake_costs_nothing_for_a_minute() {
        let mut s = Session::racing(2);
        s.send(2, Start(1));
        s.ms(1_000);
        s.send(2, finish(1, 1_000_000));
        s.send(2, Leave);
        s.ms(59_000);
        assert_eq!(
            (s.room().phase, s.room().note.as_str()),
            (Phase::Race, ALL_LEFT)
        );
        s.send(2, Watch(1));
        s.ms(5_000);
        assert_eq!((s.room().phase, s.room().note.as_str()), (Phase::Race, ""));
        assert_eq!(s.room().rider(2).unwrap().best, 1_000_000);
        // Meant this time.
        s.send(2, Leave);
        s.wait(ALONE);
        let m = s.room();
        assert_eq!(m.phase, Phase::Winner);
        assert!(m.rider(2).unwrap().out && !m.rider(1).unwrap().out);
        // Somebody who was removed cannot come back, so nobody waits.
        let mut s = Session::racing(2);
        s.referee.expel(&Identity::Named("r2".into()), s.now);
        s.ms(100);
        assert_eq!(s.room().phase, Phase::Winner);
    }

    #[test]
    fn multiple_dnfs_chase_finishes_until_cancel_or_total_attempt_limit() {
        let mut s = Session::racing(4);
        for i in 1..=4 {
            s.send(i, Start(1));
        }
        s.ms(2_000);
        s.send(1, finish(1, 2_000_000));
        s.ms(178_001);
        assert_eq!(s.room().phase, Phase::LastRun);
        assert_eq!(s.room().rider(2).unwrap().target, 0);
        s.send(2, finish(1, 180_000_000));
        s.send(3, Cancel(1));
        assert_eq!(s.room().phase, Phase::LastRun);
        s.wait(TAIL);
        let m = s.room();
        assert_eq!(m.phase, Phase::Results);
        assert!(m.rider(3).unwrap().out && m.rider(4).unwrap().out);
        assert!(!m.rider(2).unwrap().out);
        s.wait(RESULTS);
        s.reject(3, Loaded);
        s.go();
        s.reject(4, Start(2));
        assert_eq!(s.room().rider(1).unwrap().best, 0);
        s.send(2, Leave);
        s.wait(ALONE);
        assert_eq!(s.room().phase, Phase::Winner);
    }

    #[test]
    fn all_dnf_then_exact_tie_uses_reserve_once_and_shares_first() {
        let mut s = Session::racing(2);
        let old = s.referee.snapshot(1, s.now).command(Start(9));
        s.ms(192_000);
        assert_eq!((s.room().phase, s.room().round), (Phase::Loading, 1));
        s.go();
        assert!(s.referee.act(1, "r1", &s.activity(1), old, s.now).is_err());
        for id in 1..=2 {
            s.send(id, Start(1));
        }
        s.ms(1_500);
        for id in 1..=2 {
            s.send(id, finish(1, 1_500_000));
        }
        s.ms(190_500);
        assert_eq!(s.room().phase, Phase::Winner);
        assert!(s.room().riders.iter().all(|r| !r.out));
        assert!(!s.room().note.is_empty());
    }

    #[test]
    fn a_reconnected_racer_finds_everything_where_it_was() {
        let mut s = Session::racing(3);
        s.send(1, Start(1));
        s.ms(9_000);
        s.send(1, finish(1, 9_000_000));
        let before = s.room();
        // The host's game crashes, and the computer takes a while to reboot.
        s.drop(1);
        s.ms(100_000);
        let m = s.room_of(2);
        assert_eq!((m.phase, m.round), (Phase::Race, 0));
        assert_eq!(m.rider(1).unwrap().presence, Presence::Away);
        assert_ne!(m.host, 1);
        s.back(1, 51);
        let m = s.room_of(51);
        assert_eq!((m.id, m.host, m.riders.len()), (before.id, 51, 3));
        assert_eq!(m.schedule, before.schedule);
        assert!(m.order.contains(&51) && !m.order.contains(&1));
        let r = m.rider(51).unwrap();
        assert_eq!((r.best, r.presence), (9_000_000, Presence::Here));
        assert!(r.seated && !r.out && !r.loaded);
        assert_eq!(s.referee.snapshot(51, s.now).resume, 1);
        // The map must be up again first. Then the round simply goes on.
        s.reject(51, Start(2));
        s.send(51, Loaded);
        s.reject(51, Start(1));
        s.send(51, Start(2));
        s.ms(8_000);
        s.send(51, finish(2, 8_000_000));
        assert_eq!(s.room_of(51).rider(51).unwrap().best, 8_000_000);
        // A stranger with the same connection number pattern gets nothing.
        s.referee.arrive(77, &Session::who(27), "r27", s.now);
        assert!(s.referee.snapshot(77, s.now).room.is_none());
    }

    #[test]
    fn a_drop_in_any_phase_keeps_the_tournament_and_the_place() {
        for phase in [
            Phase::Lobby,
            Phase::Veto,
            Phase::Locked,
            Phase::Loading,
            Phase::Warmup,
            Phase::Countdown,
            Phase::Race,
            Phase::Results,
        ] {
            let mut s = match phase {
                Phase::Lobby | Phase::Veto | Phase::Locked => Session::lobby(2),
                _ => Session::loading(2),
            };
            if matches!(phase, Phase::Veto | Phase::Locked) {
                let pool = maps(4);
                s.send(
                    1,
                    Configure {
                        seconds: 180,
                        tiers: 1,
                        pool,
                    },
                );
                s.send(1, Begin);
                if phase == Phase::Locked {
                    s.wait(TURN * 4);
                }
            }
            if matches!(phase, Phase::Warmup | Phase::Countdown) {
                s.send(1, Loaded);
                s.send(2, Loaded);
            }
            if phase == Phase::Countdown {
                s.send(1, Ready);
                s.send(2, Ready);
            }
            if matches!(phase, Phase::Race | Phase::Results) {
                s.go();
            }
            if phase == Phase::Results {
                s.ms(180_001);
            }
            let room = s.room();
            assert_eq!(room.phase, phase);
            // Once each, and then both together.
            let steps: [(&[u32], u32); 3] = [(&[2], 1), (&[1], 51), (&[51, 52], 101)];
            for (gone, host) in steps {
                for &id in gone {
                    s.drop(id);
                }
                s.ms(1_500);
                for &id in gone {
                    s.back(id, id + 50);
                }
                let m = s.room_of(host);
                assert_eq!((m.id, m.phase, m.host), (room.id, phase, host), "{phase:?}");
                assert_eq!(m.riders.len(), 2);
                assert!(
                    m.riders
                        .iter()
                        .all(|r| r.seated && !r.out && r.presence == Presence::Here)
                );
            }
        }
    }

    #[test]
    fn the_start_waits_for_a_racer_who_just_dropped_but_not_forever() {
        let mut s = Session::loading(2);
        s.send(1, Loaded);
        s.send(2, Loaded);
        s.send(2, Ready);
        s.drop(2);
        s.send(1, Ready);
        assert_eq!(s.room().phase, Phase::Warmup);
        s.ms(40_000);
        s.back(2, 52);
        assert_eq!(s.room().phase, Phase::Warmup);
        // Ready was already given; only the map has to be up again.
        s.send(52, Loaded);
        assert_eq!(s.room().phase, Phase::Countdown);
        let mut s = Session::loading(2);
        s.send(1, Loaded);
        s.drop(2);
        s.wait(LOAD + WARMUP + COUNTDOWN);
        assert_eq!(s.room().phase, Phase::Race);
    }

    #[test]
    fn an_outage_of_everyone_pauses_between_rounds_then_expires() {
        let mut s = Session::racing(2);
        for id in 1..=2 {
            s.send(id, Start(1));
        }
        s.ms(5_000);
        for id in 1..=2 {
            s.send(id, finish(1, 5_000_000));
            s.drop(id);
        }
        s.wait(Duration::from_secs(800));
        s.back(1, 51);
        let m = s.room_of(51);
        assert_eq!((m.phase, m.round), (Phase::Results, 0));
        assert_eq!(m.rider(51).unwrap().best, 5_000_000);
        s.wait(RESULTS);
        assert_eq!(
            (s.room_of(51).phase, s.room_of(51).round),
            (Phase::Loading, 1)
        );
        s.back(2, 52);
        s.send(51, Loaded);
        s.send(52, Loaded);
        assert_eq!(s.room_of(51).phase, Phase::Warmup);
        s.drop(51);
        s.drop(52);
        s.wait(HOLD);
        assert_eq!(s.referee.snapshot(9, s.now).list.len(), 1);
        s.ms(1);
        assert!(s.referee.snapshot(9, s.now).list.is_empty());
    }

    #[test]
    fn a_casual_run_survives_the_connection_it_started_on() {
        let mut s = Session::racing(3);
        // Started before the drop, finished during it, reported 30 s late.
        s.send(1, Start(1));
        s.ms(2_000);
        s.drop(1);
        s.ms(40_000);
        s.back(1, 51);
        s.send(51, Loaded);
        s.send(51, finish(1, 12_000_000));
        assert_eq!(s.room_of(51).rider(51).unwrap().best, 12_000_000);
        // Started and finished during the drop.
        s.drop(51);
        s.ms(20_000);
        s.back(51, 101);
        s.send(101, Loaded);
        s.send(101, Start(2));
        s.reject(101, finish(2, 21_000_000));
        s.send(101, finish(2, 11_000_000));
        assert_eq!(s.room_of(101).rider(101).unwrap().best, 11_000_000);
        // That allowance ends with the reconnect.
        s.ms(6_000);
        s.send(101, Start(3));
        s.reject(101, finish(3, 5_000_000));
    }

    #[test]
    fn a_last_run_waits_briefly_for_an_absent_chaser() {
        let mut s = Session::racing(2);
        s.send(1, Start(1));
        s.ms(30_000);
        s.send(1, finish(1, 30_000_000));
        s.ms(149_000);
        s.send(2, Start(1));
        s.ms(500);
        s.drop(2);
        s.ms(501);
        assert_eq!(s.room().phase, Phase::LastRun);
        s.ms(10_000);
        s.back(2, 52);
        s.send(52, Loaded);
        s.ms(10_000);
        s.send(52, finish(1, 20_000_000));
        assert_eq!(s.room().phase, Phase::Results);
        assert!(s.room().rider(1).unwrap().out);
        // Not back: fifteen seconds, not the whole target.
        let mut s = Session::racing(2);
        s.send(1, Start(1));
        s.ms(100_000);
        s.send(1, finish(1, 100_000_000));
        s.ms(79_000);
        s.send(2, Start(1));
        s.drop(2);
        s.ms(1_001);
        s.wait(DROP);
        assert_eq!(s.room().phase, Phase::Results);
        assert!(s.room().rider(2).unwrap().out);
    }

    #[test]
    fn different_copies_change_the_map_or_sit_out_but_stop_nobody() {
        // Casual, no spare map that is not banned: a banned one is used.
        let mut s = Session::loading(3);
        let first = s.room().current().unwrap().id.clone();
        let mut odd = s.activity(3);
        odd.build = [9; 32];
        s.act(3, Loaded, &odd).unwrap();
        s.send(1, Loaded);
        s.send(2, Loaded);
        s.ms(1);
        let m = s.room();
        assert_eq!((m.phase, m.round), (Phase::Loading, 0));
        assert!(m.note.contains(&first) && m.current().unwrap().id != first);
        // Still different after two other maps: race without waiting for it.
        for _ in 0..2 {
            let mut odd = s.activity(3);
            odd.build = [9; 32];
            s.act(3, Loaded, &odd).unwrap();
            s.send(1, Loaded);
            s.send(2, Loaded);
            s.ms(1);
        }
        let m = s.room();
        assert_eq!((m.phase, m.build), (Phase::Warmup, Some([7; 32])));
        assert!(!m.rider(3).unwrap().loaded);
        assert_eq!(s.referee.snapshot(3, s.now).error, OTHER_COPY);
        s.send(3, Loaded);
        assert!(s.referee.snapshot(3, s.now).error.is_empty());
    }

    #[test]
    fn kicked_racers_cannot_reclaim_a_place_and_full_lobbies_expect_the_others() {
        let mut s = Session::racing(3);
        s.back(2, 2);
        s.drop(2);
        assert_eq!(s.referee.expected().collect::<Vec<_>>(), [&Session::who(2)]);
        s.referee.expel(&Session::who(2), s.now);
        assert_eq!(s.referee.expected().count(), 0);
        s.back(2, 52);
        assert!(s.referee.snapshot(52, s.now).room.is_none());
        assert!(!s.referee.snapshot(52, s.now).list[0].seat);
        assert_eq!(s.room().phase, Phase::Race);
    }

    // A stand-in referee: nine ticks of +forward from the start is a finish.
    // NAME.broken does not load. NAME.crash dies on the first input, once.
    fn stand_in(tag: &str, maps: &[String]) -> judge::Config {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cup-rules-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for m in maps {
            std::fs::write(dir.join(m), "").unwrap();
        }
        let exe = dir.join("referee.py");
        std::fs::write(
            &exe,
            r#"#!/usr/bin/python3
import os, struct, sys
base = os.path.join(sys.argv[2], sys.argv[3])
if os.path.exists(base + ".broken"): sys.exit(1)
out, rx = sys.stdout.buffer, sys.stdin.buffer
out.write(b"JDG1" + bytes([7]) * 32); out.flush()
n = None
while len(f := rx.read(24)) == 24:
    if os.path.exists(base + ".crash"):
        os.remove(base + ".crash"); sys.exit(1)
    if f[21]: n = None
    go = struct.unpack("<f", f[:4])[0] > 0
    if n is None: n = 0 if go else None
    elif n < 9: n += 1
    phase = 0 if n is None else 2 if n == 9 else 1
    out.write(struct.pack("<BQH", phase, (n or 0) * 15000, 1001)); out.flush()
"#,
        )
        .unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        judge::Config::new(&exe, &dir, *b"0123456789abcdef").unwrap()
    }
    fn files(range: std::ops::Range<u8>) -> Vec<String> {
        range.map(|i| format!("surf_{i}-a.bsp")).collect()
    }
    fn verified(tag: &str, extra: &[String]) -> Session {
        let mut all = files(0..40);
        all.extend_from_slice(extra);
        Session {
            referee: Referee {
                verification: Some(stand_in(tag, &all)),
                ..Referee::default()
            },
            now: Instant::now(),
        }
    }
    /// Real processes need real time; the referee's clock moves along slowly.
    #[track_caller]
    fn pump(s: &mut Session, id: u32, until: impl Fn(&Snapshot) -> bool) -> Snapshot {
        for _ in 0..1500 {
            // Also before a first success: callers loop on this.
            std::thread::sleep(Duration::from_millis(4));
            s.ms(2);
            let view = s.referee.snapshot(id, s.now);
            if until(&view) {
                return view;
            }
        }
        panic!("{:?}", s.referee.snapshot(id, s.now));
    }
    /// Keep the referee running until `done`. A lost one fails, never hangs.
    #[track_caller]
    fn settle(s: &mut Session, id: u32, done: impl Fn(&Referee) -> bool) {
        for _ in 0..1500 {
            if done(&s.referee) {
                return;
            }
            pump(s, id, |_| true);
        }
        panic!("{:?}", s.referee.snapshot(id, s.now));
    }
    fn at(phase: Phase) -> impl Fn(&Snapshot) -> bool {
        move |v| v.room.as_ref().is_some_and(|m| m.phase == phase)
    }
    fn to_locked(s: &mut Session, ids: &[u32], pool: Vec<Map>) {
        s.send(ids[0], Create);
        let room = s.room_of(ids[0]).id;
        for &id in &ids[1..] {
            s.send(id, Watch(room));
            s.send(ids[0], Seat(id, true));
        }
        s.send(
            ids[0],
            Configure {
                seconds: 180,
                tiers: 1,
                pool: pool.clone(),
            },
        );
        settle(s, ids[0], |r| {
            pool.iter().all(|m| r.checked.contains_key(&m.id))
        });
        s.send(ids[0], Begin);
        for _ in 0..2 * ids.len() {
            s.wait(TURN);
        }
        assert_eq!(s.room_of(ids[0]).phase, Phase::Locked);
    }
    fn to_race(s: &mut Session, ids: &[u32]) {
        for &id in ids {
            s.send(id, Loaded);
        }
        pump(s, ids[0], at(Phase::Warmup));
        for &id in ids {
            s.send(id, Ready);
        }
        s.wait(COUNTDOWN);
        assert_eq!(s.room_of(ids[0]).phase, Phase::Race);
    }
    fn frames(n: usize, go: bool, restart: bool) -> Vec<[u8; 24]> {
        let mut data = vec![[0; 24]; n];
        for f in &mut data {
            f[..4].copy_from_slice(&f32::to_le_bytes(if go { 450. } else { 0. }));
        }
        data[0][21] = if restart { 2 } else { 0 };
        data
    }
    impl Session {
        /// The slot a desktop with a good clock is at now.
        fn slot(&self, id: u32) -> u32 {
            let cup = &self.referee.rooms[self.referee.member(id).unwrap()];
            ((self.now - cup.go.unwrap()).as_millis() / 15) as u32
        }
        fn inputs(&mut self, id: u32, first: u32, data: Vec<[u8; 24]>) {
            self.send(id, Inputs { first, data });
        }
        /// Wait until the referee process has answered everything.
        fn drain(&mut self, id: u32) {
            pump(self, id, |_| true);
            settle(self, id, |r| {
                r.rooms[r.member(id).unwrap()]
                    .judges
                    .get(&id)
                    .is_some_and(|j| j.build.is_some() && j.drained())
            });
        }
        fn best(&self, id: u32) -> u64 {
            self.room_of(id).rider(id).unwrap().best
        }
        /// A clean run ending now. True if it counted.
        fn run(&mut self, id: u32) -> bool {
            self.ms(180);
            let first = self.slot(id) - 11;
            self.inputs(id, first, frames(11, true, true));
            self.drain(id);
            self.best(id) == 135_000
        }
    }

    #[test]
    fn a_stall_a_freeze_or_a_lost_part_only_costs_the_run_it_hits() {
        let mut s = verified("gaps", &[]);
        to_locked(&mut s, &[1, 2], maps(4));
        s.send(1, Launch);
        to_race(&mut s, &[1, 2]);
        // Late, all at once, in large batches: a 9 s network stall.
        s.ms(9_500);
        for i in 0..9 {
            s.inputs(1, i * 64, frames(64, false, i == 0));
        }
        s.drain(1);
        assert_eq!(s.referee.snapshot(1, s.now).resume, 576);
        assert!(s.run(1));
        // A run with one second of frozen game in the middle still counts.
        s.ms(1_500);
        let first = s.slot(2) - 90;
        s.inputs(2, first, frames(6, true, true));
        s.inputs(2, first + 6 + 66, frames(6, true, false));
        pump(&mut s, 2, |v| {
            v.room.as_ref().unwrap().rider(2).unwrap().best == 135_000
        });
        // Four seconds do not, and the racer is told why. The next one does.
        let s = &mut s;
        s.ms(6_000);
        let first = s.slot(1) - 300;
        s.inputs(1, first, frames(6, true, true));
        s.inputs(1, first + 6 + 280, frames(3, true, false));
        let view = pump(s, 1, |v| !v.error.is_empty());
        assert!(view.error.contains("froze"), "{}", view.error);
        assert!(s.run(1));
        assert!(s.referee.snapshot(1, s.now).error.is_empty());
        // Ahead of the clock, garbage, or hopelessly late: that run only.
        let ahead = s.slot(1) + 200;
        s.inputs(1, ahead, frames(4, true, true));
        assert!(s.referee.snapshot(1, s.now).error.contains("ahead"));
        assert!(s.run(1));
        let mut bad = frames(4, true, true);
        bad[1][23] = 1;
        s.ms(200);
        let first = s.slot(1) - 4;
        s.inputs(1, first, bad);
        assert!(s.referee.snapshot(1, s.now).error.contains("invalid"));
        // Inputs without a restart are not simulated from a wrong place.
        s.ms(200);
        let first = s.slot(1) - 12;
        s.inputs(1, first, frames(12, true, false));
        let view = pump(s, 1, |v| v.resume == first + 12);
        assert!(view.resync && view.room.unwrap().rider(1).unwrap().attempt == 0);
        assert!(s.run(1));
        s.ms(30_000);
        let first = s.slot(1) - 1000;
        s.inputs(1, first, frames(4, true, true));
        assert!(s.referee.snapshot(1, s.now).error.contains("behind"));
        assert!(s.run(1));
    }

    #[test]
    fn a_verified_run_continues_on_a_new_connection() {
        let mut s = verified("resend", &[]);
        to_locked(&mut s, &[1, 2], maps(4));
        s.send(1, Launch);
        to_race(&mut s, &[1, 2]);
        s.ms(1_000);
        let first = s.slot(1) - 5;
        s.inputs(1, first, frames(5, true, true));
        s.drain(1);
        s.drop(1);
        s.ms(20_000);
        s.back(1, 51);
        let view = s.referee.snapshot(51, s.now);
        assert_eq!((view.resume, view.resync), (first + 5, false));
        s.send(51, Loaded);
        // Everything unconfirmed again, overlapping what did arrive.
        s.inputs(51, first + 2, frames(8, true, false));
        pump(&mut s, 51, |v| {
            v.room.as_ref().unwrap().rider(51).unwrap().best == 135_000
        });
        // And after a reboot there is nothing to resend: a new run.
        s.drop(51);
        s.ms(70_000);
        s.back(51, 101);
        s.send(101, Loaded);
        assert_eq!(s.referee.rooms[0].judges.len(), 2);
        assert!(s.run(101));
    }

    #[test]
    fn a_crashed_check_restarts_for_that_racer_only() {
        let mut s = verified("crash", &[]);
        to_locked(&mut s, &[1, 2, 3], maps(6));
        s.send(1, Launch);
        to_race(&mut s, &[1, 2, 3]);
        assert!(s.run(2));
        let map = s.room().current().unwrap().id.clone();
        let dir = std::env::temp_dir().join(format!("cup-rules-{}-crash", std::process::id()));
        std::fs::write(dir.join(format!("{map}.crash")), "").unwrap();
        s.ms(300);
        let first = s.slot(1) - 11;
        s.inputs(1, first, frames(11, true, true));
        let view = pump(&mut s, 1, |v| v.resync);
        assert!(view.error.contains("restarted"));
        assert_eq!(view.room.unwrap().phase, Phase::Race);
        s.drain(1);
        assert!(s.run(1));
        assert_eq!(s.best(2), 135_000);
    }

    #[test]
    fn one_failed_check_is_no_verdict_about_a_map() {
        let mut s = verified("doubt", &["surf_2-a.broken".into()]);
        s.send(1, Create);
        s.send(
            1,
            Configure {
                seconds: 180,
                tiers: 1,
                pool: maps(4),
            },
        );
        settle(&mut s, 1, |r| r.doubted.is_some());
        assert_eq!(s.room().bad, 0);
        let maps = &s.referee.verification.as_ref().unwrap().maps;
        std::fs::remove_file(maps.join("surf_2-a.broken")).unwrap();
        settle(&mut s, 1, |r| r.checked.len() == 4);
        assert_eq!(s.room().bad, 0);
    }

    #[test]
    fn maps_the_server_cannot_run_are_found_in_setup_and_replaced_later() {
        let broken = ["surf_2-a.broken".to_owned()];
        let mut s = verified("maps", &broken);
        s.send(1, Create);
        s.send(2, Watch(1));
        s.send(1, Seat(2, true));
        let mut pool = maps(4);
        pool[1].id = "surf_nowhere".into();
        s.send(
            1,
            Configure {
                seconds: 180,
                tiers: 1,
                pool: pool.clone(),
            },
        );
        assert_eq!(s.room().bad, 0b10);
        s.reject(1, Begin);
        // Present but unloadable: found by loading it once in the background.
        assert_eq!(
            pump(&mut s, 1, |v| v.room.as_ref().unwrap().bad == 0b110).error,
            ""
        );
        s.reject(1, Begin);
        pool[1].id = "surf_7-a".into();
        pool[2].id = "surf_8-a".into();
        s.send(
            1,
            Configure {
                seconds: 180,
                tiers: 1,
                pool,
            },
        );
        assert_eq!(s.room().bad, 0);
        s.send(1, Begin);

        // It breaks after the veto: that round gets another map.
        let mut s = verified("later", &[]);
        to_locked(&mut s, &[1, 2, 3], maps(7));
        let dir = std::env::temp_dir().join(format!("cup-rules-{}-later", std::process::id()));
        let m = s.room();
        let second = m.pool[m.schedule[1] as usize].id.clone();
        std::fs::write(dir.join(format!("{second}.broken")), "").unwrap();
        s.send(1, Launch);
        to_race(&mut s, &[1, 2, 3]);
        assert!(s.run(1) && s.run(2));
        s.wait(Duration::from_secs(181));
        pump(&mut s, 1, at(Phase::Results));
        s.wait(RESULTS);
        let view = pump(&mut s, 1, |v| {
            at(Phase::Loading)(v) && v.room.as_ref().unwrap().note.contains(&second)
        });
        let m = view.room.unwrap();
        assert_eq!((m.round, m.schedule.len()), (1, 3));
        let spare = m.schedule[1];
        assert!(
            !m.decisions.contains(&spare),
            "the one unused map, not a banned one"
        );
        to_race(&mut s, &[1, 2]);
        assert!(s.run(1));
    }

    #[test]
    fn a_running_tournament_keeps_its_referee_seats() {
        let mut s = verified("seats", &[]);
        let (a, b) = ([1, 2, 3, 4], [11, 12, 13, 14, 15]);
        to_locked(&mut s, &a, maps(8));
        s.send(11, Create);
        let room = s.room_of(11).id;
        for &id in &b[1..] {
            s.send(id, Watch(room));
            s.send(11, Seat(id, true));
        }
        s.send(
            11,
            Configure {
                seconds: 180,
                tiers: 1,
                pool: maps(10),
            },
        );
        s.reject(11, Begin);
        s.send(11, Seat(15, false));
        s.send(11, Begin);
        // Both run side by side through a change of rounds.
        s.wait(TURN * 8);
        s.send(1, Launch);
        s.send(11, Launch);
        to_race(&mut s, &a);
        for id in &b[..4] {
            s.drain(*id);
        }
        s.wait(Duration::from_secs(181));
        pump(&mut s, 1, at(Phase::Results));
        s.wait(RESULTS);
        to_race(&mut s, &a);
        assert_eq!(s.room().round, 1);
        assert!(s.run(1));
    }

    #[test]
    fn another_copy_never_overrules_the_server() {
        let mut s = verified("build", &[]);
        to_locked(&mut s, &[1, 2], maps(4));
        s.send(1, Launch);
        for _ in 0..3 {
            let mut odd = s.activity(2);
            odd.build = [9; 32];
            let _ = s.act(2, Loaded, &odd);
            pump(&mut s, 1, |v| {
                v.room.as_ref().unwrap().build == Some([7; 32])
            });
            let _ = s.act(2, Loaded, &odd);
        }
        s.send(1, Loaded);
        s.drain(1);
        s.wait(LOAD);
        pump(&mut s, 1, at(Phase::Warmup));
        assert_eq!(s.referee.snapshot(2, s.now).error, OTHER_COPY);
        s.wait(WARMUP + COUNTDOWN);
        assert!(s.run(1));
    }

    // Lasting results. Everybody here has a key, except where it says so.
    fn ranked(tag: &str, ids: &[u32]) -> (Session, std::path::PathBuf) {
        let mut s = verified(tag, &[]);
        let book = s.referee.verification.as_ref().unwrap().maps.join("book");
        s.referee.rank(&book).unwrap();
        for &id in ids {
            s.key(id);
        }
        (s, book)
    }
    impl Session {
        fn key(&mut self, id: u32) {
            let key = [(id % 50) as u8; 32];
            self.referee.identify(id, Some(&key), "").unwrap();
        }
        fn places(&self, id: u32) -> Vec<(u32, u8, bool)> {
            let list = self.referee.standings(id).racers;
            list.iter()
                .map(|r| (r.id, r.place, r.change.is_some()))
                .collect()
        }
        /// Everybody in `finish` sets a time, then the round runs out.
        fn round(&mut self, ids: &[u32], finish: &[u32]) {
            to_race(self, ids);
            for &id in finish {
                assert!(self.run(id));
            }
            pump(self, ids[0], |_| true);
            // Past the buzzer, but not past the results.
            self.wait(Duration::from_secs(181));
            pump(self, ids[0], |v| {
                let phase = v.room.as_ref().unwrap().phase;
                matches!(phase, Phase::Results | Phase::Winner)
            });
        }
    }

    #[test]
    fn a_finished_tournament_is_remembered_by_place() {
        let (mut s, book) = ranked("book", &[1, 2, 3]);
        to_locked(&mut s, &[1, 2, 3], maps(6));
        s.send(1, Launch);
        // Three has no time and goes first. One outlives two.
        s.round(&[1, 2, 3], &[1, 2]);
        assert!(s.places(1).iter().all(|(_, place, _)| *place == 0));
        // Both had the same time, so nobody else went out.
        assert!(s.room_of(1).rider(3).unwrap().out);
        s.wait(RESULTS);
        s.round(&[1, 2], &[1]);
        s.wait(RESULTS);
        assert_eq!(s.room_of(1).phase, Phase::Winner);
        assert_eq!(s.places(3), [(1, 1, true), (2, 2, true), (3, 3, true)]);
        let view = s.referee.standings(2);
        assert_eq!((view.players, view.top.len()), (3, 3));
        let medals: Vec<_> = view.top.iter().map(|e| e.medals).collect();
        assert_eq!(medals, [[1, 0, 0], [0, 1, 0], [0; 3]]);
        let me = view.me.unwrap();
        assert_eq!((me.rank, me.cups, me.rating), (2, 1, 1000));
        // Once only, however long the page stays open or people come and go.
        s.send(2, Leave);
        s.wait(Duration::from_secs(20));
        assert_eq!(s.referee.standings(1).top[0].cups, 1);
        let top = s.referee.standings(1).top;
        for _ in 0..500 {
            if std::fs::read_to_string(&book).unwrap().ends_with('\n') {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        assert_eq!(Ladder::open(&book).unwrap().top(), top);
    }

    #[test]
    fn walking_out_on_a_lost_race_counts_even_if_the_winner_walks_out_too() {
        let (mut s, _) = ranked("walk", &[1, 2]);
        to_locked(&mut s, &[1, 2], maps(4));
        s.send(1, Launch);
        to_race(&mut s, &[1, 2]);
        assert!(s.run(1));
        s.send(2, Leave);
        assert_eq!(s.referee.standings(1).players, 0);
        s.send(1, Leave);
        assert!(s.referee.rooms.is_empty());
        let top = s.referee.standings(1).top;
        assert_eq!((top[0].medals[0], top[1].medals), (1, [0; 3]));
        assert!(top[0].rating > 1000 && top[1].rating < 1000);
    }

    #[test]
    fn what_does_not_count() {
        // Nobody reached a finish: a place, but no rating.
        let (mut s, _) = ranked("idle", &[1, 2]);
        to_locked(&mut s, &[1, 2], maps(4));
        s.send(1, Launch);
        to_race(&mut s, &[1, 2]);
        s.send(2, Leave);
        s.wait(ALONE);
        s.wait(ALONE);
        assert_eq!(s.room_of(1).phase, Phase::Winner);
        assert_eq!(s.places(1), [(1, 1, false), (2, 2, false)]);
        assert_eq!(s.referee.standings(1).players, 0);

        // Only one of them is known here, and a removed racer costs nobody.
        for kick in [false, true] {
            let (mut s, _) = ranked(&format!("one-{kick}"), &[1]);
            if kick {
                s.key(2);
            }
            s.referee.arrive(2, &Session::who(2), "r2", s.now);
            to_locked(&mut s, &[1, 2], maps(4));
            s.send(1, Launch);
            to_race(&mut s, &[1, 2]);
            assert!(s.run(1));
            if kick {
                s.referee.expel(&Session::who(2), s.now);
            } else {
                s.send(2, Leave);
            }
            s.wait(ALONE);
            s.wait(ALONE);
            assert_eq!(s.room_of(1).phase, Phase::Winner);
            assert_eq!(s.referee.standings(1).players, 0);
        }

        // Times nobody checked.
        let mut s = Session::racing(2);
        let book = std::env::temp_dir().join(format!("cup-casual-{}", std::process::id()));
        s.referee.rank(&book).unwrap();
        s.key(1);
        s.key(2);
        s.send(1, Start(1));
        s.ms(1_000);
        s.send(1, finish(1, 1_000_000));
        s.send(2, Leave);
        s.wait(ALONE);
        s.wait(ALONE);
        assert_eq!(s.room().phase, Phase::Winner);
        assert_eq!(s.referee.standings(1).players, 0);
        std::fs::remove_file(book).unwrap();
    }

    #[test]
    fn a_racer_stays_who_they_were_when_it_began() {
        let (mut s, _) = ranked("same", &[1, 2]);
        to_locked(&mut s, &[1, 2], maps(4));
        // Dropping out and returning with somebody else's key changes nothing.
        let before = s.referee.standings(2).racers[1].entry.clone();
        s.drop(2);
        s.back(2, 52);
        s.referee.identify(52, Some(&[77; 32]), "Other").unwrap();
        assert_eq!(s.referee.standings(52).racers[1].entry, before);
        // A new name of the same person shows at once, a taken one never.
        s.referee.identify(1, None, "Skye").unwrap();
        let name = |s: &Session| s.referee.standings(1).racers[0].entry.clone().unwrap().name;
        assert!(name(&s).starts_with("Skye-"));
        assert!(s.referee.identify(1, None, "Guest1").is_err());
        assert!(name(&s).starts_with("Skye-"));
        // A linked player needs no key and cannot be renamed by one.
        let linked = Identity::Linked(*b"abcde0123456");
        s.referee.introduce(3, &linked, "Blue-abcde");
        s.referee.identify(3, Some(&[9; 32]), "Red").unwrap();
        let me = s.referee.standings(3).me.unwrap();
        assert_eq!((me.name.as_str(), me.guest), ("Blue-abcde", false));
    }
}
