// SPDX-License-Identifier: GPL-2.0-or-later
//! Links this installation and sends its clean times, away from the game's own
//! thread. Nothing leaves this computer before the player asks for a link.
use super::{
    Ask, State, Told,
    net::{Answer, Body},
};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};
use surf_rooms::account::{Key, Link};
use wosnext::commands::LONGEST_TICKS;

/// Header, commands and checksum of a tape (src/play/local_tape.rs), and how
/// many commands the server takes: fifty minutes.
const HEADER: usize = 192;
const MOST: usize = HEADER + 24 * 200_000 + 32;
const _: () = assert!(200_000 <= LONGEST_TICKS);
/// The page is open for ten minutes.
const PATIENCE: Duration = Duration::from_secs(600);
const LOOK: Duration = Duration::from_secs(2);
const AGAIN: [u64; 5] = [5, 20, 60, 300, 900];

fn later(tries: usize) -> Duration {
    Duration::from_secs(AGAIN[tries.min(AGAIN.len() - 1)])
}

pub struct Places {
    pub key: PathBuf,
    /// What became of each tape: "DIGEST filed" or "DIGEST refused WHY".
    pub sent: PathBuf,
    pub runs: PathBuf,
}

struct Tape {
    digest: String,
    path: PathBuf,
    fresh: bool,
}
struct Trip {
    digest: String,
    fresh: bool,
    at: Instant,
    tries: usize,
}
struct Linking {
    link: Link,
    server: String,
    pin: Option<String>,
    until: Instant,
}

type Send<'a> = Box<dyn FnMut(&str, Body) -> Answer + 'a>;
pub struct Worker<'a> {
    send: Send<'a>,
    places: Places,
    told: Sender<Told>,
    key: Option<Key>,
    linked: bool,
    /// Known to have no account, not only out of reach.
    off: bool,
    /// run_send
    sending: bool,
    linking: Option<Linking>,
    sent: HashSet<String>,
    queue: VecDeque<Tape>,
    trips: VecDeque<Trip>,
    /// Ask who we are, or send the next one, not before this.
    at: Option<Instant>,
    tries: usize,
    /// Old times that arrived and that did not count, for one sentence about all
    /// of them.
    old: [usize; 2],
}

/// A clean tape of a surf map from its own start: what a board can take. Its
/// group and time are in the name already, the rest is the server's to judge.
fn sendable(path: &Path) -> Option<String> {
    use std::io::Read;
    let file = fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len() as usize;
    if !(HEADER + 32..=MOST).contains(&size) {
        return None;
    }
    let mut head = vec![];
    file.take(HEADER as u64).read_to_end(&mut head).ok()?;
    let clean =
        head.len() == HEADER && head.starts_with(b"WOSLOC01") && head[164..168] == [1, 0, 0, 0];
    let surf = clean && head[36..].starts_with(b"surf_");
    let name = path.file_stem()?.to_str()?;
    let digest = name.rsplit('-').next()?;
    let hex = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
    (surf && hex).then(|| digest.to_ascii_lowercase())
}

impl<'a> Worker<'a> {
    pub fn new(places: Places, told: Sender<Told>, send: Send<'a>) -> Self {
        let text = fs::read_to_string(&places.sent).unwrap_or_default();
        let known = text.lines().filter_map(|l| l.split(' ').next());
        Self {
            send,
            told,
            key: None,
            linked: false,
            off: false,
            sending: false,
            linking: None,
            sent: known.map(str::to_owned).collect(),
            queue: VecDeque::new(),
            trips: VecDeque::new(),
            at: Some(Instant::now()),
            tries: 0,
            old: [0; 2],
            places,
        }
    }

    pub fn run(mut self, asked: &Receiver<Ask>) {
        loop {
            let now = Instant::now();
            let wait = self.due().map(|t| t.saturating_duration_since(now));
            // Without anything to do: a look now and then costs nothing.
            match asked.recv_timeout(wait.unwrap_or(Duration::from_secs(3600))) {
                Ok(ask) => self.ask(ask),
                Err(RecvTimeoutError::Timeout) => self.step(Instant::now()),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn tell(&self, told: Told) {
        // Nobody listens any more while the game ends.
        let _ = self.told.send(told);
    }
    fn state(&self, state: State) {
        self.tell(Told::State(state));
    }
    fn post(&mut self, path: &str, form: &str) -> Answer {
        (self.send)(path, Body::Form(form))
    }
    fn due(&self) -> Option<Instant> {
        if self.linking.as_ref().is_some_and(|l| l.pin.is_none()) {
            return self.at;
        }
        let trip = self.trips.iter().map(|t| t.at).min();
        self.at.into_iter().chain(trip).min()
    }
    fn wait(&mut self, now: Instant) {
        self.at = Some(now + later(self.tries));
        self.tries += 1;
    }

    pub fn ask(&mut self, ask: Ask) {
        let now = Instant::now();
        match ask {
            Ask::Link => self.link(now),
            Ask::Number(number) => self.confirm(&number, now),
            Ask::Stop => {
                if self.linking.take().is_some() {
                    self.state(if self.linked {
                        State::Checking
                    } else {
                        State::Off
                    });
                    self.at = Some(now);
                }
            }
            Ask::Kept => self.look(true, now),
            Ask::Sending(on) => {
                self.sending = on;
                self.queue.clear();
                self.look(false, now);
            }
        }
    }

    pub fn step(&mut self, now: Instant) {
        if self.linking.is_some() {
            return self.watch(now);
        }
        if self.at.is_some_and(|t| t <= now) {
            self.at = None;
            if !self.linked {
                self.check(now);
            } else if let Some(tape) = self.queue.pop_front() {
                self.put(tape, now);
            }
        } else if let Some(i) = self.trips.iter().position(|t| t.at <= now) {
            let trip = self.trips.remove(i).unwrap();
            self.follow(trip, now);
        }
    }

    /// Whose key is it? Never asked before somebody linked one.
    fn check(&mut self, now: Instant) {
        if self.key.is_none() {
            match Key::read(&self.places.key) {
                Ok(Some(key)) => self.key = Some(key),
                Ok(None) => {
                    self.off = true;
                    return self.state(State::Off);
                }
                Err(_) => return self.state(State::Problem(DAMAGED)),
            }
        }
        self.state(State::Checking);
        let Some(server) = self.hello() else {
            self.state(State::Problem(AWAY));
            return self.wait(now);
        };
        let key = self.key.as_ref().unwrap();
        let form = key.hello(&server.0, &server.1);
        let answer = self.post("/account", &form);
        match answer.get("state") {
            "linked" | "banned" => self.known(&answer, now),
            "unlinked" if answer.get("why").is_empty() => {
                self.tries = 0;
                self.off = true;
                self.state(State::Off);
            }
            _ => {
                self.state(State::Problem(AWAY));
                self.wait(now);
            }
        }
    }
    fn hello(&mut self) -> Option<(String, String)> {
        let form = format!("pub={}", self.key.as_ref()?.public);
        let a = self.post("/hello", &form);
        let good = a.status == 200 && !a.get("server").is_empty() && !a.get("nonce").is_empty();
        good.then(|| (a.get("server").into(), a.get("nonce").into()))
    }
    fn known(&mut self, answer: &Answer, now: Instant) {
        let name = answer.get("name").to_owned();
        self.tries = 0;
        self.linked = answer.get("state") == "linked";
        self.off = false;
        if self.linked {
            self.tell(Told::Mark(answer.get("who").into()));
            self.state(State::Linked(name));
            self.look(false, now);
        } else {
            self.state(State::Banned(name));
        }
    }

    fn link(&mut self, now: Instant) {
        self.linking = None;
        self.state(State::Opening);
        if self.key.is_none() {
            let path = self.places.key.clone();
            let made = path.parent().map_or(Ok(()), fs::create_dir_all);
            let key = made.map_err(Into::into).and_then(|()| {
                Key::read(&path).and_then(|old| old.map_or_else(|| Key::create(&path), Ok))
            });
            match key {
                Ok(key) => self.key = Some(key),
                Err(_) => return self.state(State::Problem(DAMAGED)),
            }
        }
        let (Some((server, _)), Some(link)) = (self.hello(), Link::new()) else {
            return self.state(State::Problem(AWAY));
        };
        let form = self.key.as_ref().unwrap().start(&server, &link);
        let answer = self.post("/link/start", &form);
        if answer.get("ok") != "1" {
            return self.state(State::Problem(match answer.get("why") {
                "slow" => SLOW,
                _ => AWAY,
            }));
        }
        self.state(State::Waiting(link.page()));
        self.at = Some(now + LOOK);
        self.linking = Some(Linking {
            link,
            server,
            pin: None,
            until: now + PATIENCE,
        });
    }

    /// Has somebody signed in on the page yet?
    fn watch(&mut self, now: Instant) {
        let Some(l) = &self.linking else { return };
        if l.pin.is_some() {
            self.at = None;
            return;
        }
        if now >= l.until {
            self.linking = None;
            self.at = None;
            return self.state(State::Problem(EXPIRED));
        }
        let form = format!("tag={}", l.link.tag());
        let answer = self.post("/link/wait", &form);
        self.at = Some(now + LOOK);
        match answer.get("state") {
            "ready" => {
                self.at = None;
                self.linking.as_mut().unwrap().pin = Some(answer.get("pin").into());
                self.state(State::Number {
                    name: answer.get("name").into(),
                    was: answer.get("was").into(),
                });
            }
            "gone" => {
                self.linking = None;
                self.at = None;
                self.state(State::Problem(match answer.get("why") {
                    "banned" => BANNED,
                    _ => EXPIRED,
                }));
            }
            _ => (),
        }
    }
    fn confirm(&mut self, number: &str, now: Instant) {
        // One try: World of Surf gives this page's number up after it.
        let Some(l) = self.linking.take() else { return };
        let (Some(pin), Some(key)) = (&l.pin, &self.key) else {
            return;
        };
        self.state(State::Checking);
        let form = key.confirm(&l.server, &l.link, pin, number);
        let answer = self.post("/link/confirm", &form);
        match (answer.get("ok"), answer.get("why")) {
            ("1", _) => self.known(&answer, now),
            (_, "number") => self.state(State::Problem(WRONG)),
            (_, "code") => self.state(State::Problem(EXPIRED)),
            (_, "banned") => self.state(State::Problem(BANNED)),
            // It may have worked although the answer got lost.
            _ => {
                self.state(State::Problem(AWAY));
                self.at = Some(now + later(0));
            }
        }
    }

    /// The best clean tape of each route that the server does not know yet.
    fn look(&mut self, fresh: bool, now: Instant) {
        if !self.sending {
            return;
        }
        let mut best = BTreeMap::<String, (u32, PathBuf)>::new();
        let folders = fs::read_dir(&self.places.runs)
            .into_iter()
            .flatten()
            .flatten();
        for file in folders
            .flat_map(|d| fs::read_dir(d.path()))
            .flatten()
            .flatten()
        {
            let name = file.file_name();
            // 1-GROUP-TICKS-DIGEST.wosl; the group is build, route and class.
            let Some(name) = name.to_str().and_then(|n| n.strip_suffix(".wosl")) else {
                continue;
            };
            let part = name.split('-').collect::<Vec<_>>();
            let ["1", group, ticks, _] = part[..] else {
                continue;
            };
            let Ok(ticks) = ticks.parse() else { continue };
            if best.get(group).is_none_or(|b| ticks < b.0) {
                best.insert(group.into(), (ticks, file.path()));
            }
        }
        let going = |s: &Self, digest: &str| {
            s.sent.contains(digest)
                || s.queue.iter().any(|t| t.digest == digest)
                || s.trips.iter().any(|t| t.digest == digest)
        };
        for (_, path) in best.into_values() {
            if let Some(digest) = sendable(&path)
                && !going(self, &digest)
            {
                let tape = Tape {
                    digest,
                    path,
                    fresh,
                };
                // What was just flown first.
                if fresh {
                    self.queue.push_front(tape);
                } else {
                    self.queue.push_back(tape);
                }
            }
        }
        if self.linked {
            if !self.queue.is_empty() && self.at.is_none_or(|t| t > now) {
                (self.at, self.tries) = (Some(now), 0);
            }
            self.count();
        } else {
            // Kept for the day somebody links. Once is enough to say it.
            if !self.queue.is_empty() && fresh && self.off && self.linking.is_none() {
                self.tell(Told::Hint);
            }
            self.queue.clear();
        }
    }
    fn count(&self) {
        self.tell(Told::Waiting(self.queue.len() + self.trips.len()));
    }

    fn put(&mut self, tape: Tape, now: Instant) {
        let Ok(bytes) = fs::read(&tape.path) else {
            // A faster one has taken its place since.
            return self.next(now);
        };
        let key = self.key.as_ref().unwrap();
        let (public, signature) = (key.public.clone(), key.run(&tape.digest));
        let answer = (self.send)("/run", Body::Tape(&bytes, &public, &signature));
        match (answer.status, answer.get("state"), answer.get("why")) {
            (403, _, "unlinked") => {
                self.linked = false;
                self.off = true;
                self.queue.clear();
                self.trips.clear();
                self.state(State::Off);
                self.tell(Told::News(UNLINKED.into(), true));
            }
            (403, _, "banned") => {
                self.linked = false;
                self.queue.clear();
                self.state(State::Problem(BANNED));
            }
            (200 | 202, "queued" | "checked", _) => {
                self.trips.push_back(Trip {
                    digest: tape.digest,
                    fresh: tape.fresh,
                    at: now + Duration::from_secs(3),
                    tries: 0,
                });
                self.next(now);
            }
            (200 | 409 | 422, "filed" | "refused", _) => {
                self.over(&tape.digest, tape.fresh, &answer);
                self.next(now);
            }
            // Nobody there, too much at once, or an answer that is none.
            _ => {
                self.queue.push_front(tape);
                self.wait(now);
            }
        }
    }
    fn next(&mut self, now: Instant) {
        self.tries = 0;
        if !self.queue.is_empty() {
            self.at = Some(now + Duration::from_millis(300));
        }
        self.count();
        if self.queue.is_empty() && self.trips.is_empty() && self.old != [0; 2] {
            let [good, bad] = std::mem::take(&mut self.old);
            let times = |n: usize| format!("{n} saved time{}", if n == 1 { "" } else { "s" });
            let (good, bad) = (
                (good > 0).then(|| format!("{} checked and sent to World of Surf.", times(good))),
                (bad > 0).then(|| format!("{} did not count, the console says why.", times(bad))),
            );
            let text = good.into_iter().chain(bad).collect::<Vec<_>>().join(" ");
            self.tell(Told::News(text, false));
        }
    }
    fn follow(&mut self, mut trip: Trip, now: Instant) {
        let answer = (self.send)(&format!("/run/{}", trip.digest), Body::None);
        match (answer.status, answer.get("state")) {
            (200, "filed" | "refused") => {
                self.over(&trip.digest, trip.fresh, &answer);
                self.next(now);
            }
            // It does not know it: send it again with the next look.
            (404, _) => self.next(now),
            _ => {
                trip.at = now + later(trip.tries);
                trip.tries += 1;
                self.trips.push_back(trip);
            }
        }
    }

    /// The server's last word on a tape.
    fn over(&mut self, digest: &str, fresh: bool, answer: &Answer) {
        let (state, why) = (answer.get("state"), answer.get("why"));
        self.sent.insert(digest.into());
        let line = format!("{digest} {state} {why}");
        let noted = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.places.sent)
            .and_then(|mut f| writeln!(f, "{}", line.trim_end()));
        if noted.is_err() {
            self.tell(Told::Log(
                "Could not note a sent time. Check cfg/ permissions.".into(),
            ));
        }
        let text = said(answer);
        if fresh {
            self.tell(Told::News(text, state != "filed"));
        } else {
            self.old[usize::from(state != "filed")] += 1;
            self.tell(Told::Log(text));
        }
        if state == "filed" {
            self.tell(Told::Filed);
        }
    }
}

pub const AWAY: &str =
    "World of Surf does not answer right now. Your times stay here and are sent later.";
const DAMAGED: &str = "The file cfg/account.key cannot be used. Move it away and link again.";
const SLOW: &str = "Too many tries. Wait a minute, then try again.";
const EXPIRED: &str = "That took too long, or the page was used already. Start again.";
const WRONG: &str = "Those were not the four digits from the page. Start again.";
const BANNED: &str = "This Steam account cannot put times on the World of Surf boards.";
const UNLINKED: &str = "Steam is not linked any more. Link it again on the Account page.";

/// One sentence for the player.
fn said(a: &Answer) -> String {
    let route = (a.number("track") as u16, a.number("leg") as u16);
    let mut what = a.get("map").to_owned();
    if route != (0, 0) {
        what += &format!(" {}", crate::console::browser::route_name(route, false));
    }
    let clock = |ms: u64| crate::play::saves::clock(ms as f64 / 1000.);
    let time = a.number("ticks") * 15;
    if a.get("state") == "filed" {
        let (rank, total, best) = (a.number("rank"), a.number("total"), a.number("best"));
        return match a.get("tier") {
            "ranked" if best > 0 && best < time => {
                format!(
                    "{what}: {} sent. Your official best is {}.",
                    clock(time),
                    clock(best)
                )
            }
            "ranked" if rank > 0 => {
                format!(
                    "{what}: {} is #{rank} of {total} on the official board.",
                    clock(time)
                )
            }
            "ranked" => format!("{what}: {} is on the official board.", clock(time)),
            _ => format!(
                "{what}: {} counts for medals. Next has no official board on this map yet.",
                clock(time)
            ),
        };
    }
    let why = match a.get("why") {
        "other map" | "other zones" => {
            "your copy differs from the lobbies'. Get the map again in Free Play"
        }
        "version" => "it was flown with an older version of the game",
        "other run" | "other time" => "the server could not repeat it",
        "too slow" | "not checked" => "the server could not check it",
        "other player" => "another player sent the same run",
        "saves" | "start" | "map" | "length" | "damaged" => "boards do not take this kind of run",
        _ => "World of Surf did not take it",
    };
    if what.is_empty() {
        what = "This time".into();
    }
    format!("{what}: not on the official board, {why}.")
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
