// SPDX-License-Identifier: GPL-2.0-or-later
//! Small, bounded, versioned records. No URLs, paths or console commands on this stream.
use super::*;
use std::{fmt::Write, str::FromStr};

// Fields are space terminated. A text field is prefixed with its UTF-8 byte length.
// Never allocate from an unchecked count, even on a trusted directory connection.
pub(super) struct Reader<'a>(pub(super) &'a str);
impl<'a> Reader<'a> {
    pub(super) fn word(&mut self) -> Option<&'a str> {
        let (s, rest) = self.0.split_once(' ')?;
        self.0 = rest;
        Some(s)
    }
    pub(super) fn num<T: FromStr>(&mut self) -> Option<T> {
        self.word()?.parse().ok()
    }
    pub(super) fn text(&mut self, limit: usize) -> Option<String> {
        let n: usize = self.num()?;
        if n > limit {
            return None;
        }
        let (val, rest) = self.0.split_at_checked(n)?;
        self.0 = rest.strip_prefix(' ')?;
        (!val.chars().any(char::is_control)).then(|| val.into())
    }
    pub(super) fn many<T>(
        &mut self,
        limit: usize,
        f: impl FnMut(&mut Self) -> Option<T>,
    ) -> Option<Vec<T>> {
        let n: usize = self.num()?;
        if n > limit {
            return None;
        }
        std::iter::repeat_with({
            let mut f = f;
            move || f(self)
        })
        .take(n)
        .collect()
    }
    pub(super) fn name(&mut self) -> Option<String> {
        let name = self.text(16)?;
        crate::wire::valid_name(&name).then_some(name)
    }
    fn pool(&mut self) -> Option<Vec<Map>> {
        self.many(16, |r| {
            Some(Map {
                id: map_id(r.text(128)?)?,
                tier: r.num()?,
            })
        })
    }
    fn progress(&mut self) -> Option<Option<u16>> {
        match self.num()? {
            1001 => Some(None),
            p @ 0..=1000 => Some(Some(p)),
            _ => None,
        }
    }
    fn phase(&mut self) -> Option<Phase> {
        use Phase::*;
        [
            Lobby, Veto, Locked, Loading, Warmup, Countdown, Race, LastRun, Results, Winner,
        ]
        .get(self.num::<usize>()?)
        .copied()
    }
}
fn map_id(id: String) -> Option<String> {
    (!id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')))
    .then_some(id)
}
pub(super) fn text(s: &mut String, v: &str) {
    write!(s, "{} {v} ", v.len()).unwrap()
}
fn put_pool(s: &mut String, pool: &[Map]) {
    write!(s, "{} ", pool.len()).unwrap();
    for m in pool {
        text(s, &m.id);
        write!(s, "{} ", m.tier).unwrap();
    }
}
impl Command {
    pub(crate) fn encode(&self) -> String {
        use Action::*;
        let mut s = format!("C1 {} {} ", self.room, self.round);
        match &self.action {
            Create => s.push_str("create "),
            Watch(id) => write!(s, "watch {id} ").unwrap(),
            Leave => s.push_str("leave "),
            Seat(id, on) => write!(s, "seat {id} {on} ").unwrap(),
            Configure {
                seconds,
                tiers,
                pool,
            } => {
                write!(s, "set {seconds} {tiers} ").unwrap();
                put_pool(&mut s, pool)
            }
            Begin => s.push_str("begin "),
            Choose { turn, index } => write!(s, "choose {turn} {index} ").unwrap(),
            Launch => s.push_str("launch "),
            Loaded => s.push_str("loaded "),
            Ready => s.push_str("ready "),
            Inputs { first, data } => {
                write!(s, "inputs {first} {} ", data.len()).unwrap();
                for frame in data {
                    for byte in frame {
                        write!(s, "{byte:02x}").unwrap();
                    }
                }
                s.push(' ');
            }
            Start(id) => write!(s, "start {id} ").unwrap(),
            Cancel(id) => write!(s, "cancel {id} ").unwrap(),
            Progress {
                attempt,
                elapsed,
                progress,
            } => write!(
                s,
                "progress {attempt} {elapsed} {} ",
                progress.unwrap_or(1001)
            )
            .unwrap(),
            Finish { attempt, elapsed } => write!(s, "finish {attempt} {elapsed} ").unwrap(),
        }
        s
    }
    #[cfg(any(feature = "relay", test))]
    pub(crate) fn decode(s: &str) -> Option<Self> {
        use Action::*;
        if s.len() > 4096 {
            return None;
        }
        let mut r = Reader(s.strip_prefix("C1 ")?);
        let room = r.num()?;
        let round = r.num()?;
        let action = match r.word()? {
            "create" => Create,
            "watch" => Watch(r.num()?),
            "leave" => Leave,
            "seat" => Seat(r.num()?, r.num()?),
            "set" => Configure {
                seconds: r.num()?,
                tiers: r.num()?,
                pool: r.pool()?,
            },
            "begin" => Begin,
            "choose" => Choose {
                turn: r.num()?,
                index: r.num()?,
            },
            "launch" => Launch,
            "loaded" => Loaded,
            "ready" => Ready,
            "inputs" => {
                let first = r.num()?;
                let count: usize = r.num()?;
                let text = r.word()?;
                if !(1..=BATCH).contains(&count) || text.len() != count * 48 || !text.is_ascii() {
                    return None;
                }
                let mut data = vec![[0; 24]; count];
                for (i, v) in data.iter_mut().flatten().enumerate() {
                    *v = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
                }
                Inputs { first, data }
            }
            "start" => Start(r.num()?),
            "cancel" => Cancel(r.num()?),
            "progress" => Progress {
                attempt: r.num()?,
                elapsed: r.num()?,
                progress: r.progress()?,
            },
            "finish" => Finish {
                attempt: r.num()?,
                elapsed: r.num()?,
            },
            _ => return None,
        };
        r.0.is_empty().then_some(Self {
            room,
            round,
            action,
        })
    }
}
impl Snapshot {
    #[cfg(any(feature = "relay", test))]
    pub(crate) fn encode(&self) -> String {
        let mut s = format!(
            "S3 {} {} {} {} {} ",
            self.verified,
            self.me,
            self.resume,
            self.resync,
            self.list.len()
        );
        for l in &self.list {
            write!(
                s,
                "{} {} {} {} {} ",
                l.id, l.phase as u8, l.racers, l.viewers, l.seat
            )
            .unwrap();
            text(&mut s, &l.host);
            text(&mut s, &l.map);
        }
        text(&mut s, &self.error);
        if let Some(m) = &self.room {
            write!(
                s,
                "{} {} {} {} {} {} {} {} ",
                m.id, m.host, m.phase as u8, m.remaining_ms, m.seconds, m.tiers, m.round, m.bad
            )
            .unwrap();
            text(&mut s, &m.note);
            if let Some(hash) = m.build {
                for v in hash {
                    write!(s, "{v:02x}").unwrap();
                }
            }
            s.push(' ');
            put_pool(&mut s, &m.pool);
            write!(s, "{} ", m.riders.len()).unwrap();
            for p in &m.riders {
                text(&mut s, &p.name);
                let flags = p.seated as u8
                    | (p.out as u8) << 1
                    | (p.loaded as u8) << 2
                    | (p.ready as u8) << 3
                    | (p.chasing as u8) << 4
                    | (p.presence as u8) << 5;
                write!(
                    s,
                    "{} {flags} {} {} {} {} {} ",
                    p.id,
                    p.best,
                    p.attempt,
                    p.elapsed,
                    p.progress.unwrap_or(1001),
                    p.target
                )
                .unwrap();
            }
            write!(s, "{} ", m.order.len()).unwrap();
            for v in &m.order {
                write!(s, "{v} ").unwrap();
            }
            for values in [&m.decisions, &m.schedule] {
                write!(s, "{} ", values.len()).unwrap();
                for v in values {
                    write!(s, "{v} ").unwrap();
                }
            }
        }
        s
    }
    pub(crate) fn decode(s: &str) -> Option<Self> {
        if s.len() > 16384 {
            return None;
        }
        let mut r = Reader(s.strip_prefix("S3 ")?);
        let verified = r.num()?;
        let me = r.num()?;
        let resume = r.num()?;
        let resync = r.num()?;
        let list = r.many(16, |r| {
            let id = r.num()?;
            let phase = r.phase()?;
            let racers = r.num()?;
            let viewers = r.num()?;
            let seat = r.num()?;
            let host = r.name()?;
            let map = r.text(128)?;
            if !map.is_empty() {
                map_id(map.clone())?;
            }
            Some(Listing {
                id,
                phase,
                racers,
                viewers,
                seat,
                host,
                map,
            })
        })?;
        let error = r.text(512)?;
        let room = if r.0.is_empty() {
            None
        } else {
            let id = r.num()?;
            let host = r.num()?;
            let phase = r.phase()?;
            let remaining_ms = r.num()?;
            let seconds = r.num()?;
            let tiers = r.num()?;
            let round = r.num()?;
            let bad = r.num()?;
            let note = r.text(1024)?;
            let build = match r.word()? {
                "" => None,
                hex if hex.len() == 64 && hex.is_ascii() => {
                    let mut hash = [0; 32];
                    for (i, v) in hash.iter_mut().enumerate() {
                        *v = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
                    }
                    Some(hash)
                }
                _ => return None,
            };
            let pool = r.pool()?;
            let riders = r.many(24, |r| {
                let name = r.name()?;
                let id = r.num()?;
                let f: u8 = r.num()?;
                let presence = match f >> 5 {
                    0 => Presence::Here,
                    1 => Presence::Away,
                    2 => Presence::Left,
                    _ => return None,
                };
                Some(Rider {
                    name,
                    id,
                    seated: f & 1 != 0,
                    out: f & 2 != 0,
                    loaded: f & 4 != 0,
                    ready: f & 8 != 0,
                    chasing: f & 16 != 0,
                    best: r.num()?,
                    attempt: r.num()?,
                    elapsed: r.num()?,
                    progress: r.progress()?,
                    target: r.num()?,
                    presence,
                })
            })?;
            let order = r.many(8, Reader::num)?;
            let decisions = r.many(16, Reader::num)?;
            let schedule = r.many(8, Reader::num)?;
            let m = Match {
                id,
                host,
                phase,
                remaining_ms,
                seconds,
                tiers,
                pool,
                riders,
                order,
                decisions,
                schedule,
                round,
                build,
                bad,
                note,
            };
            if m.rider(me).is_none()
                || m.decisions
                    .iter()
                    .chain(&m.schedule)
                    .any(|&i| i as usize >= m.pool.len())
            {
                return None;
            }
            Some(m)
        };
        r.0.is_empty().then_some(Self {
            verified,
            me,
            resume,
            resync,
            list,
            error,
            room,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_and_bounds() {
        let pool = vec![Map {
            id: "surf_demo".into(),
            tier: 2,
        }];
        let snap = Snapshot {
            verified: true,
            me: 103,
            resume: 4_294,
            resync: true,
            list: vec![Listing {
                id: 1,
                seat: true,
                host: "Skye".into(),
                ..Default::default()
            }],
            room: Some(Match {
                id: 1,
                host: 103,
                phase: Phase::LastRun,
                seconds: 300,
                pool: pool.clone(),
                riders: vec![Rider {
                    id: 103,
                    name: "Skye".into(),
                    seated: true,
                    loaded: true,
                    ready: true,
                    chasing: true,
                    progress: Some(666),
                    target: 46800000,
                    presence: Presence::Left,
                    ..Default::default()
                }],
                schedule: vec![0],
                note: "Last run · keep going".into(),
                build: Some([9; 32]),
                bad: 1 << 15,
                ..Default::default()
            }),
            error: String::new(),
        };
        let wire = snap.encode();
        assert_eq!(Snapshot::decode(&wire), Some(snap.clone()));
        for (i, _) in wire.char_indices() {
            let _ = Snapshot::decode(&wire[..i]);
        }
        assert!(Snapshot::decode(&format!("{wire}x")).is_none());
        assert!(Snapshot::decode("S3 true 2 0 false 999999999 ").is_none());
        for act in [
            Action::Watch(1),
            Action::Inputs {
                first: 8,
                data: vec![[255; 24]; BATCH],
            },
            Action::Configure {
                seconds: 302,
                tiers: 3,
                pool,
            },
            Action::Progress {
                attempt: 1,
                elapsed: 43800000,
                progress: None,
            },
            Action::Finish {
                attempt: 1,
                elapsed: 46110000,
            },
        ] {
            let cmd = snap.command(act);
            assert_eq!(Command::decode(&cmd.encode()), Some(cmd));
        }
        for invalid in [
            "C1 1 0 ready x",
            "C1 1 0 set 300 1 1 4 ../x 1 ",
            "C1 1 0 progress 1 3 65535 ",
            "C1 1 0 set 300 1 17 ",
        ] {
            assert!(Command::decode(invalid).is_none());
        }
    }
}
