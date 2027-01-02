// SPDX-License-Identifier: GPL-2.0-or-later
//! Little-endian records for the private worker pipe and negotiated room lane.
//! Only the server supplies positions. Reject unknown flags, non-finite floats,
//! oversized lists and incomplete frames before exposing anything to a mover.
use super::*;

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (bytes, rest) = self.0.split_at_checked(N)?;
        self.0 = rest;
        bytes.try_into().ok()
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.array::<1>()?[0])
    }
    fn short(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.array()?))
    }
    fn word(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.array()?))
    }
    fn float(&mut self, max: f32) -> Option<f32> {
        let f = f32::from_le_bytes(self.array()?);
        (f.abs() <= max).then_some(f)
    }
    fn vec(&mut self) -> Option<V> {
        Some([
            self.float(1048576.)?,
            self.float(1048576.)?,
            self.float(1048576.)?,
        ])
    }
    fn pick<T: Copy>(&mut self, items: &[T]) -> Option<T> {
        items.get(self.byte()? as usize).copied()
    }
}
fn vector(v: &mut Vec<u8>, p: V) {
    for x in p {
        v.extend(x.to_le_bytes())
    }
}
fn words(v: &mut Vec<u8>, values: &[u32]) {
    for x in values {
        v.extend(x.to_le_bytes())
    }
}

impl Input {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(29);
        words(&mut v, &[self.seq, self.round, self.seen_ms]);
        for x in [self.yaw, self.pitch, self.forward, self.side] {
            v.extend(x.to_le_bytes())
        }
        v.push(self.jump as u8 | (self.duck as u8) << 1 | (self.walk as u8) << 2 | self.press << 3);
        v
    }
    fn read(d: &mut Reader) -> Option<Self> {
        let seq = d.word()?;
        let round = d.word()?;
        let seen_ms = d.word()?;
        let yaw = d.float(720.)?;
        let pitch = d.float(90.)?;
        let forward = d.float(450.)?;
        let side = d.float(450.)?;
        let flags = d.byte()?;
        (flags < 128 && flags & 96 != 96 && seq != 0).then_some(Self {
            seq,
            round,
            seen_ms,
            yaw,
            pitch,
            forward,
            side,
            jump: flags & 1 != 0,
            duck: flags & 2 != 0,
            walk: flags & 4 != 0,
            press: flags >> 3,
        })
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let mut d = Reader(b);
        let input = Self::read(&mut d)?;
        d.0.is_empty().then_some(input)
    }
}

pub fn encode_seats(seats: &[Seat]) -> Vec<u8> {
    let mut v = vec![seats.len() as u8];
    for s in seats {
        words(&mut v, &[s.id, s.rtt_ms]);
        v.push(s.inputs.len() as u8);
        for input in &s.inputs {
            v.extend(input.encode())
        }
    }
    v
}
pub fn decode_seats(b: &[u8]) -> Option<Vec<Seat>> {
    let mut d = Reader(b);
    let n = d.byte()? as usize;
    if n > LIMIT {
        return None;
    }
    let mut seats = Vec::<Seat>::with_capacity(n);
    for _ in 0..n {
        let id = d.word()?;
        if id == 0 || seats.iter().any(|s| s.id == id) {
            return None;
        }
        let rtt_ms = d.word()?.min(2000);
        let count = d.byte()?;
        if count > 64 {
            return None;
        }
        let inputs = (0..count)
            .map(|_| Input::read(&mut d))
            .collect::<Option<_>>()?;
        seats.push(Seat { id, rtt_ms, inputs });
    }
    d.0.is_empty().then_some(seats)
}
impl Snapshot {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(24 + 140 * self.riders.len() + 24 * self.objects.len());
        v.extend([self.mode as u8, self.phase as u8, self.winner]);
        words(&mut v, &[self.now_ms, self.round, self.until_ms]);
        for x in self.score {
            v.extend(x.to_le_bytes())
        }
        v.push(self.ffa as u8);
        v.extend(self.champion.to_le_bytes());
        v.push(self.riders.len() as u8);
        for r in &self.riders {
            words(&mut v, &[r.id, r.life, r.ack]);
            v.extend([
                r.team,
                r.alive as u8
                    | (r.duck as u8) << 1
                    | (r.ground as u8) << 2
                    | (r.vote_ffa as u8) << 3,
                r.weapon as u8,
                r.balls,
                r.fires,
                r.swing_side,
            ]);
            v.extend(r.kos.to_le_bytes());
            v.extend(r.round_kos.to_le_bytes());
            v.extend(r.deaths.to_le_bytes());
            v.extend(r.hits.to_le_bytes());
            v.extend(r.wins.to_le_bytes());
            v.extend(r.ping.to_le_bytes());
            vector(&mut v, r.pos);
            vector(&mut v, r.vel);
            vector(&mut v, [r.pitch, r.yaw, r.eye]);
            words(
                &mut v,
                &[
                    r.swing_ms,
                    r.ready_ms,
                    r.toss_ms,
                    r.dizzy_until,
                    r.ko_ms,
                    r.hit_ms,
                    r.pickup_ms,
                    r.killer,
                ],
            );
            // A body needs its launch, a living rider the mover's memory.
            if r.alive {
                for x in r.carry {
                    v.extend(x.to_le_bytes());
                }
            } else {
                vector(&mut v, r.launch);
                let b = r.blow;
                v.push(b.cause as u8 | (b.hot as u8) << 3 | (b.dizzy as u8) << 4);
                v.push(b.wait);
                vector(&mut v, b.spot);
            }
        }
        v.extend((self.objects.len() as u16).to_le_bytes());
        for o in &self.objects {
            v.extend(o.id.to_le_bytes());
            v.push(o.kind as u8 | (o.state as u8) << 3 | (o.hot as u8) << 6);
            vector(&mut v, o.pos);
            // Static stocks dominate Courtyard. Leave flight fields off the wire.
            if o.state != Flight::Rest {
                vector(&mut v, o.vel);
                words(&mut v, &[o.owner, o.target, o.since_ms, o.deadline_ms]);
                v.extend(o.hits.to_le_bytes());
            }
        }
        v
    }
    pub fn decode(b: &[u8]) -> Option<Self> {
        let mut d = Reader(b);
        let mode = d.pick(&Mode::BOTH)?;
        let phase = d.pick(&[Phase::Warmup, Phase::Freeze, Phase::Live, Phase::Result])?;
        let winner = d.byte()?;
        let now_ms = d.word()?;
        let round = d.word()?;
        let until_ms = d.word()?;
        let score = [d.short()?, d.short()?];
        let ffa = d.pick(&[false, true])?;
        let champion = d.word()?;
        let n = d.byte()? as usize;
        if n > LIMIT || winner > 2 {
            return None;
        }
        let mut riders = Vec::<Rider>::with_capacity(n);
        for _ in 0..n {
            let id = d.word()?;
            let life = d.word()?;
            let ack = d.word()?;
            let team = d.byte()?;
            let flags = d.byte()?;
            let weapon = d.pick(&[Weapon::Bat, Weapon::Stick, Weapon::Lance])?;
            let balls = d.byte()?;
            let fires = d.byte()?;
            let swing_side = d.byte()?;
            if id == 0
                || riders.iter().any(|r| r.id == id)
                || team > 2
                || flags >= 16
                || swing_side > 2
            {
                return None;
            }
            let kos = d.short()?;
            let round_kos = d.short()?;
            let deaths = d.short()?;
            let hits = d.short()?;
            let wins = d.short()?;
            let ping = d.short()?;
            let pos = d.vec()?;
            let vel = d.vec()?;
            let pitch = d.float(90.)?;
            let yaw = d.float(720.)?;
            let eye = d.float(128.)?;
            let mut rider = Rider {
                id,
                life,
                ack,
                team,
                alive: flags & 1 != 0,
                duck: flags & 2 != 0,
                ground: flags & 4 != 0,
                weapon,
                balls,
                fires,
                swing_side,
                kos,
                round_kos,
                deaths,
                hits,
                wins,
                ping,
                vote_ffa: flags & 8 != 0,
                pos,
                vel,
                pitch,
                yaw,
                eye,
                swing_ms: d.word()?,
                ready_ms: d.word()?,
                toss_ms: d.word()?,
                dizzy_until: d.word()?,
                ko_ms: d.word()?,
                hit_ms: d.word()?,
                pickup_ms: d.word()?,
                killer: d.word()?,
                carry: [0.; 14],
                launch: [0.; 3],
                blow: Blow::default(),
            };
            if rider.alive {
                for x in &mut rider.carry {
                    *x = d.float(65536.)?;
                }
            } else {
                rider.launch = d.vec()?;
                let f = d.byte()?;
                if f >= 32 {
                    return None;
                }
                rider.blow = Blow {
                    cause: *[
                        Cause::Fall,
                        Cause::Bat,
                        Cause::Stick,
                        Cause::Lance,
                        Cause::Bomb,
                    ]
                    .get(usize::from(f & 7))?,
                    hot: f & 8 != 0,
                    dizzy: f & 16 != 0,
                    wait: d.byte()?,
                    spot: d.vec()?,
                };
            }
            riders.push(rider);
        }
        let count = d.short()? as usize;
        if count > 512 {
            return None;
        }
        let mut objects = Vec::with_capacity(count);
        for _ in 0..count {
            let id = d.word()?;
            let f = d.byte()?;
            if f >= 128 {
                return None;
            }
            let kind = *[Kind::Ball, Kind::Fire, Kind::Stick, Kind::Lance, Kind::Bomb]
                .get((f & 7) as usize)?;
            let state = *[
                Flight::Rest,
                Flight::Toss,
                Flight::Flying,
                Flight::Held,
                Flight::Latched,
            ]
            .get(((f >> 3) & 7) as usize)?;
            let mut o = Object {
                id,
                kind,
                state,
                hot: f & 64 != 0,
                pos: d.vec()?,
                ..Default::default()
            };
            if state != Flight::Rest {
                o.vel = d.vec()?;
                o.owner = d.word()?;
                o.target = d.word()?;
                o.since_ms = d.word()?;
                o.deadline_ms = d.word()?;
                o.hits = d.short()?;
            }
            objects.push(o)
        }
        d.0.is_empty().then_some(Self {
            mode,
            phase,
            winner,
            ffa,
            champion,
            now_ms,
            round,
            until_ms,
            score,
            riders,
            objects,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_and_seat_bounds() {
        let cmd = Input {
            seq: 3,
            press: 2,
            side: -450.,
            jump: true,
            ..Default::default()
        };
        assert_eq!(Input::decode(&cmd.encode()), Some(cmd));
        for side in [f32::INFINITY, f32::NAN, 451.] {
            assert!(Input::decode(&Input { side, ..cmd }.encode()).is_none())
        }
        let seat = Seat {
            id: 8,
            inputs: vec![cmd],
            rtt_ms: 300,
        };
        assert_eq!(
            decode_seats(&encode_seats(std::slice::from_ref(&seat))).unwrap()[0].inputs,
            [cmd]
        );
        assert!(decode_seats(&encode_seats(&[seat.clone(), seat])).is_none());
    }
    #[test]
    fn complete_frames_only() {
        let s = Snapshot {
            mode: Mode::Bomb,
            phase: Phase::Live,
            score: [3, 1],
            riders: vec![
                Rider {
                    id: 5,
                    weapon: Weapon::Lance,
                    alive: true,
                    team: 1,
                    carry: [1.; 14],
                    deaths: 3,
                    ping: 300,
                    ..Default::default()
                },
                Rider {
                    id: 6,
                    team: 2,
                    ko_ms: 900,
                    pickup_ms: 30,
                    launch: [280., 0., 430.],
                    hits: 7,
                    wins: 2,
                    blow: Blow {
                        cause: Cause::Bomb,
                        hot: true,
                        dizzy: true,
                        spot: [-10., 4., 50.],
                        wait: 65,
                    },
                    ..Default::default()
                },
            ],
            objects: vec![
                Object {
                    kind: Kind::Bomb,
                    state: Flight::Latched,
                    target: 5,
                    hot: true,
                    ..Default::default()
                },
                Object::default(),
            ],
            ..Default::default()
        };
        let mut b = s.encode();
        assert_eq!(Snapshot::decode(&b), Some(s));
        for i in 0..b.len() {
            assert!(Snapshot::decode(&b[..i]).is_none())
        }
        b.push(1);
        assert!(Snapshot::decode(&b).is_none());
    }
}
