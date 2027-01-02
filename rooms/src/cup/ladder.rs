// SPDX-License-Identifier: GPL-2.0-or-later
//! Lasting results, as the players see them. They travel on a stream of their
//! own that either side may not know, so a release with rankings and one
//! without still race each other.
use super::codec::{Reader, text};
use std::{fmt::Write, sync::Arc};

/// How many of the best go to every player.
pub const TOP: usize = 50;
/// Longest name a guest can choose. Five digits of their own are added.
pub const NAME: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medal {
    Gold,
    Silver,
    Bronze,
}
/// Whoever comes last gets none, however small the field.
pub fn medal(place: u8, racers: usize) -> Option<Medal> {
    match place {
        1 => Some(Medal::Gold),
        2 if racers > 2 => Some(Medal::Silver),
        3 if racers > 3 => Some(Medal::Bronze),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// From one. Zero before the first tournament that counted.
    pub rank: u32,
    pub name: String,
    /// Known by a key in their game folder, not by a linked account.
    pub guest: bool,
    pub rating: u16,
    /// Gold, silver, bronze.
    pub medals: [u32; 3],
    pub cups: u32,
}

/// Somebody in the tournament the reader is in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Racer {
    /// As in the tournament's own list.
    pub id: u32,
    /// Absent for whoever this server does not know.
    pub entry: Option<Entry>,
    /// Zero until the tournament is over.
    pub place: u8,
    /// What it did to their rating. None when it did not count for them.
    pub change: Option<i16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standings {
    pub me: Option<Entry>,
    pub players: u32,
    pub top: Arc<Vec<Entry>>,
    pub racers: Vec<Racer>,
}
impl Standings {
    pub fn racer(&self, id: u32) -> Option<&Racer> {
        self.racers.iter().find(|r| r.id == id)
    }
}

/// What a guest may call themselves. The digits that follow tell two people
/// with the same name apart, and nobody can choose those.
pub fn valid_alias(name: &str) -> bool {
    (1..=NAME).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("guest"))
}

/// The first line of a player, and every later change of name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hello {
    pub key: Option<[u8; 32]>,
    pub name: String,
}
impl Hello {
    pub fn encode(&self) -> String {
        let mut s = String::from("K1 ");
        match &self.key {
            Some(key) => key.iter().for_each(|b| write!(s, "{b:02x}").unwrap()),
            None => s.push('-'),
        }
        s.push(' ');
        text(&mut s, &self.name);
        s
    }
    #[cfg(any(feature = "relay", test))]
    pub fn decode(s: &str) -> Option<Self> {
        let mut r = Reader(s.strip_prefix("K1 ")?);
        let key = match r.word()? {
            "-" => None,
            hex if hex.len() == 64 && hex.is_ascii() => {
                let mut key = [0; 32];
                for (i, v) in key.iter_mut().enumerate() {
                    *v = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
                }
                Some(key)
            }
            _ => return None,
        };
        let name = r.text(NAME)?;
        ((name.is_empty() || valid_alias(&name)) && r.0.is_empty()).then_some(Self { key, name })
    }
}

#[cfg(any(feature = "relay", test))]
fn put(s: &mut String, e: &Entry) {
    text(s, &e.name);
    let [gold, silver, bronze] = e.medals;
    write!(
        s,
        "{} {} {} {gold} {silver} {bronze} {} ",
        e.rank, e.guest, e.rating, e.cups
    )
    .unwrap();
}
fn take(r: &mut Reader) -> Option<Entry> {
    Some(Entry {
        name: r.name()?,
        rank: r.num()?,
        guest: r.num()?,
        rating: r.num()?,
        medals: [r.num()?, r.num()?, r.num()?],
        cups: r.num()?,
    })
}
// A list of none or one.
#[cfg(any(feature = "relay", test))]
fn put_maybe(s: &mut String, e: Option<&Entry>) {
    match e {
        None => s.push_str("0 "),
        Some(e) => {
            s.push_str("1 ");
            put(s, e);
        }
    }
}
fn take_maybe(r: &mut Reader) -> Option<Option<Entry>> {
    Some(r.many(1, take)?.pop())
}

impl Standings {
    #[cfg(any(feature = "relay", test))]
    pub(crate) fn encode(&self) -> String {
        let mut s = format!("L1 {} ", self.players);
        put_maybe(&mut s, self.me.as_ref());
        write!(s, "{} ", self.top.len()).unwrap();
        for e in self.top.iter() {
            put(&mut s, e);
        }
        write!(s, "{} ", self.racers.len()).unwrap();
        for r in &self.racers {
            write!(s, "{} {} ", r.id, r.place).unwrap();
            match r.change {
                Some(n) => write!(s, "{n} ").unwrap(),
                None => s.push_str("- "),
            }
            put_maybe(&mut s, r.entry.as_ref());
        }
        s
    }
    pub(crate) fn decode(s: &str) -> Option<Self> {
        let mut r = Reader(s.strip_prefix("L1 ")?);
        let players = r.num()?;
        let me = take_maybe(&mut r)?;
        let top = Arc::new(r.many(TOP, take)?);
        let racers = r.many(24, |r| {
            Some(Racer {
                id: r.num()?,
                place: r.num()?,
                change: match r.word()? {
                    "-" => None,
                    n => Some(n.parse().ok()?),
                },
                entry: take_maybe(r)?,
            })
        })?;
        r.0.is_empty().then_some(Self {
            me,
            players,
            top,
            racers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standings_and_hello_round_trip_and_reject_anything_else() {
        let entry = |name: &str| Entry {
            rank: 2,
            name: name.into(),
            guest: true,
            rating: 1043,
            medals: [3, 0, 1],
            cups: 9,
        };
        let full = Standings {
            me: Some(entry("Skye-0a1b2")),
            players: 4_000,
            top: Arc::new(vec![entry("Abcdefghij-0a1b2"); TOP]),
            racers: (0..24)
                .map(|i| Racer {
                    id: u32::MAX - i,
                    entry: (i % 2 == 0).then(|| entry("Skye-0a1b2")),
                    place: i as u8,
                    change: (i % 3 == 0).then_some(-53),
                })
                .collect(),
        };
        for s in [Standings::default(), full] {
            let wire = s.encode();
            assert!(wire.len() < crate::wire::RANKS, "{}", wire.len());
            assert_eq!(Standings::decode(&wire), Some(s));
            for i in 0..wire.len() {
                assert!(Standings::decode(&wire[..i]).is_none());
            }
            assert!(Standings::decode(&format!("{wire}0 ")).is_none());
        }
        assert!(Standings::decode("L1 1 0 51 ").is_none());
        for key in [None, Some([0xa7; 32])] {
            for name in ["", "Skye_2"] {
                let hello = Hello {
                    key,
                    name: name.into(),
                };
                assert_eq!(Hello::decode(&hello.encode()), Some(hello));
            }
        }
        for bad in [
            "K1 - 5 Gue st ",
            "K1 - 7 Guest12 ",
            "K1 - 11 Abcdefghijk ",
            "K1 a7 0  ",
            "K1 - 0  x",
            "K2 - 0  ",
        ] {
            assert!(Hello::decode(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_last_racer_never_gets_a_medal() {
        let given = |n: usize| (1..=n as u8).filter_map(|p| medal(p, n)).count();
        assert_eq!([2, 3, 4, 8].map(given), [1, 2, 3, 3]);
        assert_eq!(medal(1, 2), Some(Medal::Gold));
        assert_eq!(medal(0, 8), None);
    }
}
