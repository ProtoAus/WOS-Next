// SPDX-License-Identifier: GPL-2.0-or-later
//! Headless, fixed-step Courtyard simulation. This BSP has speed pads but no
//! moving doors or trains: geometry is shared, trigger edges belong to seats.
use crate::{
    arena::{self, Input, Kind, Mode, Rider, V, World, pipe},
    maps,
    pack::{Result, check, entities, field},
    play::{
        Cmd, Player,
        surf::{Moment, Surf},
    },
};
use std::{io, path::Path};

struct Slot {
    id: u32,
    player: Player,
    state: Moment,
}
struct Courtyard {
    map: Surf,
    slots: Vec<Slot>,
    starts: [Vec<Player>; 2],
    spots: Vec<(Kind, V)>,
    defaults: Cmd,
}
impl Courtyard {
    fn load(path: &Path) -> Result<Self> {
        let mut digest = [0; 32];
        let (files, _) = maps::read_bsp(arena::MAP, path, false, true, Some(&mut digest))?;
        check(
            digest == arena::BUILD,
            "arena needs the approved surf_courtyard.bsp build",
        )?;
        let map = Surf::read(&files)?;
        let mut starts = [Vec::new(), Vec::new()];
        let mut spots = Vec::new();
        for e in entities(&files)? {
            let class = field(&e, "classname");
            let Some(mut p) = crate::play::surf::pose(&e) else {
                continue;
            };
            match class {
                "info_player_terrorist" | "info_player_counterterrorist" => {
                    // Some authored origins are exactly on a floor plane.
                    let base = p.pos[2];
                    for lift in [0., 1., 4., 18., 36., 64.] {
                        p.pos[2] = base + lift;
                        if map.clear_spawn(p.pos) {
                            starts[usize::from(class == "info_player_counterterrorist")].push(p);
                            break;
                        }
                    }
                }
                "weapon_scout" => spots.push((Kind::Stick, p.pos)),
                "weapon_awp" => spots.push((Kind::Lance, p.pos)),
                "weapon_hegrenade" => spots.push((Kind::Fire, p.pos)),
                "weapon_p90" => spots.push((Kind::Ball, p.pos)),
                _ => (),
            }
        }
        check(
            starts.iter().all(|s| s.len() >= arena::LIMIT / 2) && spots.len() == 115,
            "incomplete Courtyard arena layout",
        )?;
        let slots = (0..arena::LIMIT)
            .map(|_| {
                Ok(Slot {
                    id: 0,
                    player: Player::default(),
                    state: map.moment()?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            map,
            slots,
            starts,
            spots,
            defaults: Cmd::native_defaults(),
        })
    }
    fn roster(&mut self, seats: &[arena::Seat]) {
        for slot in &mut self.slots {
            if !seats.iter().any(|s| s.id == slot.id) {
                slot.id = 0;
            }
        }
    }
}
impl World for Courtyard {
    fn spawn(&mut self, r: &mut Rider, ordinal: usize) {
        let points = &self.starts[usize::from(r.team == 2)];
        let p = points[ordinal % points.len()];
        let at = self
            .slots
            .iter()
            .position(|s| s.id == r.id)
            .or_else(|| self.slots.iter().position(|s| s.id == 0))
            .expect("one slot per admitted rider");
        let slot = &mut self.slots[at];
        slot.id = r.id;
        slot.player = p;
        self.map.pose(&p);
        self.map.save_into(&mut slot.state);
        r.carry = self.map.arena_read();
        apply(r, p);
    }
    fn step(&mut self, r: &mut Rider, input: Input) {
        let Some(slot) = self.slots.iter_mut().find(|s| s.id == r.id) else {
            return;
        };
        self.map.resume(&slot.state);
        let p = &mut slot.player;
        p.pos = r.pos;
        p.vel = r.vel;
        p.yaw = r.yaw;
        p.pitch = r.pitch;
        let cmd = Cmd {
            forward: input.forward,
            side: input.side,
            jump: input.jump as i32,
            duck: input.duck as i32,
            walk: input.walk as i32,
            ..self.defaults
        };
        self.map.step(p, cmd, None);
        self.map.save_into(&mut slot.state);
        r.carry = self.map.arena_read();
        apply(r, *p);
    }
    fn trace(&self, from: V, to: V, radius: f32) -> Option<(f32, V)> {
        self.map.projectile(from, to, radius)
    }
    fn pickups(&self) -> Vec<(Kind, V)> {
        self.spots.clone()
    }
}
fn apply(r: &mut Rider, p: Player) {
    r.pos = p.pos;
    r.vel = p.vel;
    r.yaw = p.yaw % 360.;
    r.pitch = p.pitch;
    r.eye = p.eye;
    r.ground = p.grounded != 0;
    r.duck = p.ducked != 0;
}

pub(crate) fn run(name: &str, path: &Path) -> Result<()> {
    let mode = Mode::from_key(name).ok_or("unknown Courtyard mode")?;
    let mut world = Courtyard::load(path)?;
    let mut game = arena::sim::Match::new(mode);
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    pipe::write(&mut output, pipe::READY)?;
    loop {
        let data = match pipe::read(&mut input) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let seats = arena::codec::decode_seats(&data).ok_or("invalid seats")?;
        world.roster(&seats);
        if seats.is_empty() {
            game = arena::sim::Match::new(mode);
        }
        let snapshot = game.tick(&mut world, &seats);
        pipe::write(&mut output, &snapshot.encode())?;
    }
}
