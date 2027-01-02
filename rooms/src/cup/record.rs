// SPDX-License-Identifier: GPL-2.0-or-later
//! The server's own book of finished tournaments. One line each, only ever
//! added to. Everything shown (rating, medals, rank) is worked out from those
//! lines again at every start, so there is nothing else to keep in step.
//!
//!   cup SECONDS WHO NAME PLACE [WHO NAME PLACE]...
//!   name WHO NAME
//!   remove WHO
//!
//! WHO is `s` and a linked account's handle, `n` and the name of an invited
//! member, `g` and a guest's hashed key, or `-` for somebody unknown. An
//! operator can add a `remove` line while the relay is stopped.
use super::ladder::{Entry, TOP, medal, valid_alias};
use crate::{Result, relay::Identity};
use std::{
    collections::{HashMap, VecDeque},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    sync::{Arc, mpsc},
    time::{SystemTime, UNIX_EPOCH},
};

const START: f64 = 1000.;
/// The most one opponent can take or give, as in chess.
const STEP: f64 = 24.;
/// A newcomer finds their level sooner.
const FIRST_STEP: f64 = 40.;
const NEW: u32 = 5;
const DAY: u64 = 24 * 60 * 60;
/// The same two people can meet this often in a day at full value. After
/// that every further meeting is worth half of the one before.
const MEETINGS: i32 = 3;
const LARGEST: u64 = 256 << 20;

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Who(String);
impl Who {
    pub fn guest(key: &[u8; 32]) -> Self {
        // Never keep the key itself: whoever reads the book must not be able
        // to play as somebody else.
        let mut input = b"wos-racer-1".to_vec();
        input.extend(key);
        let digest = ring::digest::digest(&ring::digest::SHA256, &input);
        let hex: String = digest.as_ref()[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Self(format!("g{hex}"))
    }
    pub fn member(identity: &Identity) -> Self {
        match identity {
            Identity::Named(name) => Self(format!("n{name}")),
            Identity::Linked(handle) => Self(format!("s{}", String::from_utf8_lossy(handle))),
        }
    }
    fn parse(s: &str) -> Option<Self> {
        let hex = |s: &str, n: usize| {
            s.len() == n
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        match s.as_bytes().first()? {
            b'g' if hex(&s[1..], 32) => {}
            b's' if hex(&s[1..], 12) => {}
            b'n' if crate::wire::valid_name(&s[1..]) => {}
            _ => return None,
        }
        Some(Self(s.into()))
    }
    pub fn is_guest(&self) -> bool {
        self.0.starts_with('g')
    }
}

#[derive(Clone, Debug)]
struct Person {
    name: String,
    rating: f64,
    medals: [u32; 3],
    cups: u32,
    rank: u32,
}
impl Person {
    fn shown(&self) -> u16 {
        self.rating.round().clamp(0., 9999.) as u16
    }
}

/// Somebody at the end of a tournament. Their place counts from one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Finisher {
    pub who: Option<Who>,
    pub name: String,
    pub place: u8,
}

#[derive(Default)]
pub(crate) struct Ladder {
    people: HashMap<Who, Person>,
    meetings: VecDeque<(u64, Vec<Who>)>,
    top: Arc<Vec<Entry>>,
    book: Option<mpsc::Sender<String>>,
}

fn seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Ladder {
    pub fn open(path: &Path) -> Result<Self> {
        let mut options = File::options();
        options.read(true).append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        if fs::symlink_metadata(path).is_ok_and(|m| !m.is_file() || m.len() > LARGEST) {
            return Err("tournament results: expected an ordinary file".into());
        }
        let mut file = options.open(path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let mut ladder = Self::default();
        for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
            // One bad line, such as the last one before a power cut, must
            // never keep the lobby closed or hide everything else.
            if !line.is_empty()
                && std::str::from_utf8(line)
                    .ok()
                    .and_then(|s| ladder.read(s))
                    .is_none()
            {
                eprintln!("tournament results: skipped line {}", i + 1);
            }
        }
        ladder.sort();
        if bytes.last().is_some_and(|b| *b != b'\n') {
            file.write_all(b"\n")?;
        }
        file.sync_all()?;
        // A slow disk must not hold up anybody's race.
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::Builder::new()
            .name("results".into())
            .spawn(move || {
                for line in rx {
                    if let Err(e) = file
                        .write_all(line.as_bytes())
                        .and_then(|()| file.sync_data())
                    {
                        eprintln!("tournament results: cannot save: {e}");
                    }
                }
            })?;
        ladder.book = Some(tx);
        Ok(ladder)
    }

    fn write(&self, line: String) {
        if let Some(book) = &self.book {
            let _ = book.send(line + "\n");
        }
    }

    fn read(&mut self, line: &str) -> Option<()> {
        let mut words = line.split(' ');
        match words.next()? {
            "cup" => {
                let at = words.next()?.parse().ok()?;
                let rest: Vec<_> = words.collect();
                if !(2..=8).contains(&(rest.len() / 3)) || rest.len() % 3 != 0 {
                    return None;
                }
                let field: Vec<_> = rest
                    .chunks(3)
                    .map(|f| {
                        Some(Finisher {
                            who: if f[0] == "-" {
                                None
                            } else {
                                Some(Who::parse(f[0])?)
                            },
                            name: crate::wire::valid_name(f[1]).then(|| f[1].to_owned())?,
                            place: f[2].parse().ok().filter(|p| (1..=8).contains(p))?,
                        })
                    })
                    .collect::<Option<_>>()?;
                self.count(at, &field);
            }
            "name" => {
                let who = Who::parse(words.next()?)?;
                let name = words.next().filter(|s| crate::wire::valid_name(s))?;
                self.people.get_mut(&who)?.name = name.into();
                return words.next().is_none().then_some(());
            }
            "remove" => {
                self.people.remove(&Who::parse(words.next()?)?);
                return words.next().is_none().then_some(());
            }
            _ => return None,
        }
        Some(())
    }

    /// A finished tournament: what it did to each racer's rating.
    pub fn record(&mut self, field: &[Finisher]) -> Vec<Option<i16>> {
        let at = seconds();
        let changes = self.count(at, field);
        if changes.iter().any(Option::is_some) {
            let mut line = format!("cup {at}");
            for f in field {
                let who = f.who.as_ref().map_or("-", |w| &w.0);
                line += &format!(" {who} {} {}", f.name, f.place);
            }
            self.write(line);
            self.sort();
        }
        changes
    }

    fn count(&mut self, at: u64, field: &[Finisher]) -> Vec<Option<i16>> {
        let mut known = Vec::<(usize, Who)>::new();
        for (i, f) in field.iter().enumerate() {
            // The same person twice, from two windows, is one racer.
            if let Some(who) = &f.who
                && known.iter().all(|(_, w)| w != who)
            {
                known.push((i, who.clone()));
            }
        }
        let mut changes = vec![None; field.len()];
        if known.len() < 2 {
            return changes;
        }
        while self
            .meetings
            .front()
            .is_some_and(|(then, _)| at.saturating_sub(*then) >= DAY)
        {
            self.meetings.pop_front();
        }
        for (i, who) in &known {
            let name = &field[*i].name;
            self.people
                .entry(who.clone())
                .and_modify(|p| p.name.clone_from(name))
                .or_insert_with(|| Person {
                    name: name.clone(),
                    rating: START,
                    medals: [0; 3],
                    cups: 0,
                    rank: 0,
                });
        }
        let before: Vec<f64> = known.iter().map(|(_, w)| self.people[w].rating).collect();
        for (a, (i, who)) in known.iter().enumerate() {
            let mut sum = 0.;
            for (b, (j, other)) in known.iter().enumerate() {
                if a == b {
                    continue;
                }
                let met = self
                    .meetings
                    .iter()
                    .filter(|(_, all)| all.contains(who) && all.contains(other))
                    .count() as i32;
                let value = 0.5f64.powi((met + 1 - MEETINGS).max(0));
                let expected = 1. / (1. + 10f64.powf((before[b] - before[a]) / 400.));
                let score = match field[*i].place.cmp(&field[*j].place) {
                    std::cmp::Ordering::Less => 1.,
                    std::cmp::Ordering::Equal => 0.5,
                    std::cmp::Ordering::Greater => 0.,
                };
                sum += value * (score - expected);
            }
            let p = self.people.get_mut(who).unwrap();
            let step = if p.cups < NEW { FIRST_STEP } else { STEP };
            let old = p.shown();
            // Beating seven is worth more than beating one, but not seven
            // times as much: it was one evening.
            p.rating = (p.rating + step * sum / ((known.len() - 1) as f64).sqrt()).max(0.);
            p.cups += 1;
            if let Some(m) = medal(field[*i].place, field.len()) {
                p.medals[m as usize] += 1;
            }
            changes[*i] = Some((i32::from(p.shown()) - i32::from(old)) as i16);
        }
        self.meetings
            .push_back((at, known.into_iter().map(|(_, w)| w).collect()));
        changes
    }

    fn sort(&mut self) {
        let mut all: Vec<_> = self.people.iter_mut().collect();
        all.sort_by(|(a, p), (b, q)| {
            q.shown()
                .cmp(&p.shown())
                .then(q.medals.cmp(&p.medals))
                .then(q.cups.cmp(&p.cups))
                .then(a.cmp(b))
        });
        for (i, (_, p)) in all.iter_mut().enumerate() {
            p.rank = i as u32 + 1;
        }
        let top = all
            .iter()
            .take(TOP)
            .map(|(who, p)| Self::entry(who, p))
            .collect();
        self.top = Arc::new(top);
    }
    fn entry(who: &Who, p: &Person) -> Entry {
        Entry {
            rank: p.rank,
            name: p.name.clone(),
            guest: who.is_guest(),
            rating: p.shown(),
            medals: p.medals,
            cups: p.cups,
        }
    }

    pub fn top(&self) -> Arc<Vec<Entry>> {
        self.top.clone()
    }
    pub fn players(&self) -> u32 {
        self.people.len() as u32
    }
    /// Also for somebody who has not finished a tournament yet.
    pub fn find(&self, who: &Who, name: &str) -> Entry {
        self.people.get(who).map_or_else(
            || Entry {
                name: name.into(),
                guest: who.is_guest(),
                rating: START as u16,
                ..Entry::default()
            },
            |p| Self::entry(who, p),
        )
    }

    /// The name a guest goes by. None when it belongs to somebody else.
    pub fn alias(&self, who: &Who, wanted: &str) -> Option<String> {
        let digits = &who.0[1..6];
        if wanted.is_empty() {
            return Some(match self.people.get(who) {
                Some(p) => p.name.clone(),
                None => format!("Guest-{digits}"),
            });
        }
        // Guests come and go. Linked players and members keep their names.
        let taken = self.people.iter().any(|(other, p)| {
            let stem = p.name.rsplit_once('-').map_or(&*p.name, |(s, _)| s);
            !other.is_guest() && stem.eq_ignore_ascii_case(wanted)
        });
        (valid_alias(wanted) && !taken).then(|| format!("{wanted}-{digits}"))
    }
    pub fn rename(&mut self, who: &Who, name: &str) {
        if let Some(p) = self.people.get_mut(who)
            && p.name != name
        {
            p.name = name.into();
            self.write(format!("name {} {name}", who.0));
            self.sort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(i: u8) -> Who {
        Who::guest(&[i; 32])
    }
    fn field(places: &[u8]) -> Vec<Finisher> {
        places
            .iter()
            .enumerate()
            .map(|(i, &place)| Finisher {
                who: Some(who(i as u8)),
                name: format!("r{i}"),
                place,
            })
            .collect()
    }
    fn temp(tag: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("cup-book-{}-{tag}", std::process::id()));
        let _ = fs::remove_file(&path);
        path
    }
    fn saved(path: &Path, lines: usize) -> String {
        for _ in 0..500 {
            let text = fs::read_to_string(path).unwrap();
            if text.lines().count() >= lines {
                return text;
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        panic!("not saved");
    }

    #[test]
    fn winning_raises_losing_lowers_and_upsets_move_more() {
        let mut l = Ladder::default();
        assert_eq!(l.record(&field(&[1, 2])), [Some(20), Some(-20)]);
        // The favourite gains less than the outsider would.
        let favourite = l.record(&field(&[1, 2]))[0].unwrap();
        assert!((1..20).contains(&favourite), "{favourite}");
        let upset = l.record(&field(&[2, 1]));
        assert!(upset[1].unwrap() > 20 && upset[0].unwrap() < -20);
        // A shared first place between equals changes nothing.
        assert_eq!(
            Ladder::default().record(&field(&[1, 1])),
            [Some(0), Some(0)]
        );
        let eight = Ladder::default().record(&field(&[1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(eight.windows(2).all(|p| p[0] > p[1]));
        assert_eq!(eight[0], eight[7].map(|n| -n));
        assert!((40..80).contains(&eight[0].unwrap()));
    }

    #[test]
    fn strangers_and_second_windows_do_not_move_ratings() {
        let mut l = Ladder::default();
        let mut pair = field(&[1, 2]);
        pair[1].who = None;
        assert_eq!(l.record(&pair), [None, None]);
        pair[1].who = pair[0].who.clone();
        assert_eq!(l.record(&pair), [None, None]);
        assert_eq!((l.players(), l.top().len()), (0, 0));
        // A third, unknown racer still took the bronze they could have had.
        let mut four = field(&[1, 3, 4, 2]);
        four[3].who = None;
        let changes = l.record(&four);
        assert!(changes[3].is_none() && changes[0] > changes[1]);
        assert_eq!(l.find(&who(1), "").medals, [0, 0, 1]);
        assert_eq!(l.find(&who(2), "").medals, [0; 3]);
    }

    #[test]
    fn beating_the_same_friend_all_day_soon_stops_paying() {
        let (mut l, at) = (Ladder::default(), 1_000_000);
        let mut won = || l.count(at, &field(&[1, 2]))[0].unwrap();
        let gains: Vec<_> = (0..9).map(|_| won()).collect();
        assert!(gains[2] > 12 && gains[3] < gains[2] * 2 / 3, "{gains:?}");
        assert!(gains[6..].iter().sum::<i16>() <= 2, "{gains:?}");
        assert!(l.count(at + DAY, &field(&[2, 1]))[1].unwrap() > 12);
    }

    #[test]
    fn a_restart_or_a_power_cut_loses_nothing_that_was_saved() {
        let path = temp("replay");
        let mut l = Ladder::open(&path).unwrap();
        l.record(&field(&[1, 2, 3, 4]));
        l.record(&field(&[2, 1, 3, 3]));
        l.rename(&who(3), "Skye-00000");
        let top = l.top();
        assert_eq!(saved(&path, 3).lines().count(), 3);
        drop(l);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // Half a line, then a fresh start: the next result is intact.
        let mut torn = File::options().append(true).open(&path).unwrap();
        torn.write_all(b"cup 17000 g0123").unwrap();
        drop(torn);
        let mut l = Ladder::open(&path).unwrap();
        assert_eq!(l.top(), top);
        l.record(&field(&[1, 2]));
        saved(&path, 5);
        let top = l.top();
        drop(l);
        assert_eq!(Ladder::open(&path).unwrap().top(), top);
        // The operator can take somebody out again.
        let mut file = File::options().append(true).open(&path).unwrap();
        writeln!(file, "remove {}", who(0).0).unwrap();
        let l = Ladder::open(&path).unwrap();
        assert_eq!(l.players(), 3);
        assert_eq!(l.find(&who(0), "x").cups, 0);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn nothing_but_an_ordinary_file_is_opened_and_bad_lines_are_skipped() {
        let path = temp("bad");
        assert!(Ladder::open(&std::env::temp_dir()).is_err());
        let good = who(1).0;
        let other = who(2).0;
        fs::write(
            &path,
            format!(
                "cup 5 {good} A 1\ncup 5 {good} A 1 {other} B\ncup 5 {good} A 9 {other} B 2\n\
                 cup x {good} A 1 {other} B 2\nname {good} A\nbye\n\u{ff}\n\
                 cup 5 {good} A b 1 {other} B 2\ncup 5 q0 A 1 {other} B 2\n\
                 cup 5 {good} A-1 1 {other} B 2\n"
            ),
        )
        .unwrap();
        let l = Ladder::open(&path).unwrap();
        assert_eq!(l.players(), 2);
        assert_eq!(l.top()[0].name, "A-1");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn guests_choose_a_name_but_not_the_digits_or_a_linked_players_name() {
        let mut l = Ladder::default();
        let linked = Who::member(&Identity::Linked(*b"abcde0123456"));
        let mut pair = field(&[1, 2]);
        pair[1].who = Some(linked.clone());
        pair[1].name = "Blue_Rider-abcde".into();
        l.record(&pair);
        let me = who(0);
        let digits = &me.0[1..6];
        assert_eq!(l.alias(&me, "").unwrap(), "r0");
        assert_eq!(l.alias(&who(9), "").unwrap().len(), 11);
        assert_eq!(l.alias(&me, "Skye").unwrap(), format!("Skye-{digits}"));
        for bad in ["blue_rider", "Guest", "guest7", "a-b", "a b", "elevenchars"] {
            assert!(l.alias(&me, bad).is_none(), "{bad}");
        }
        assert!(!me.0.contains(&"00".repeat(8)));
        assert!(l.find(&me, "").guest && !l.find(&linked, "").guest);
    }
}
