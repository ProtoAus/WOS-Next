// SPDX-License-Identifier: GPL-2.0-or-later
//! Fixed numeric effects only. Do not execute map outputs or console strings.
use super::{
    names::{Filter, When},
    *,
};
use crate::pack::check;
use std::collections::BTreeMap;

pub(super) enum Event {
    Teleport {
        dest: Player,
        mode: i32,
        speed: f32,
        snap: bool,
        turn: bool,
        landmark: Option<V>,
    },
    /// Momentum: where the next `Back` leads.
    Progress(Player),
    /// To the last `Progress` someone stepped in.
    Back(Exit),
    Push(V),
    /// The pad's own direction, and a horizontal and a vertical speed.
    Speed {
        dir: V,
        across: Gauge,
        upward: Gauge,
    },
    /// Once for each time someone steps in, see logic.rs.
    Deeds(Vec<usize>),
}
/// How someone comes out of a teleport that has no landmark.
#[derive(Clone, Copy)]
pub(super) struct Exit {
    pub mode: i32,
    pub speed: f32,
    pub snap: bool,
    pub turn: bool,
}
/// What a speed trigger does with the speed it finds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Gauge {
    Keep,
    Set(f32),
    AtLeast(f32),
    AtMost(f32),
}
impl Gauge {
    fn read(mode: i32, value: f32) -> Self {
        match mode {
            1 => Self::Set(value),
            2 => Self::AtLeast(value),
            3 => Self::AtMost(value),
            _ => Self::Keep,
        }
    }
    fn of(self, now: f32) -> f32 {
        match self {
            Self::Keep => now,
            Self::Set(v) => v,
            Self::AtLeast(v) => now.max(v),
            Self::AtMost(v) => now.min(v),
        }
    }
}
#[derive(Clone, Copy)]
struct Frame {
    pos: V,
    axis: [V; 3],
    half: [f32; 2],
}
pub(super) struct Door {
    entry: Frame,
    exit: Frame,
}
/// Switched on under either spelling of its name.
fn set(e: &Entity, key: &str, lower: &str) -> bool {
    [key, lower]
        .iter()
        .any(|k| !matches!(field(e, k), "" | "0"))
}
fn forward(angles: V) -> V {
    let (s, c) = angles[1].to_radians().sin_cos();
    let (sp, cp) = angles[0].to_radians().sin_cos();
    [cp * c, cp * s, -sp]
}
impl Frame {
    fn read(e: &Entity) -> Option<Self> {
        let a = vector(e, "angles").unwrap_or(ZERO);
        let (sy, cy) = a[1].to_radians().sin_cos();
        let (sp, cp) = a[0].to_radians().sin_cos();
        let (sr, cr) = a[2].to_radians().sin_cos();
        let right = [sy, -cy, 0.];
        let up = [sp * cy, sp * sy, cp];
        let axis = [
            forward(a),
            sub(scale(right, cr), scale(up, sr)),
            add(scale(up, cr), scale(right, sr)),
        ];
        let half = [number(e, "width")?, number(e, "height")?];
        if half.iter().any(|v| !(1.0..=16384.).contains(v)) {
            return None;
        }
        Some(Self {
            pos: vector(e, "origin")?,
            axis,
            half,
        })
    }
}
impl Door {
    fn rotate(&self, v: V) -> V {
        let [x, y, z] = self.entry.axis.map(|axis| dot(axis, v));
        let [a, b, c] = self.exit.axis;
        add(add(scale(a, -x), scale(b, -y)), scale(c, z))
    }
    fn cross(&self, from: V, p: &mut Player, h: f32, hulls: &Hulls) -> bool {
        let centre = [0., 0., h * 0.5];
        let rel = |pos| sub(add(pos, centre), self.entry.pos);
        let a = rel(from);
        let b = rel(p.pos);
        let [n, right, up] = self.entry.axis;
        let (d, e) = (dot(a, n), dot(b, n));
        if d <= 0. || e > 0. {
            return false;
        }
        let impact = add(a, scale(sub(b, a), d / (d - e)));
        if dot(impact, right).abs() > self.entry.half[0]
            || dot(impact, up).abs() > self.entry.half[1]
        {
            return false;
        }
        let end = sub(add(self.exit.pos, self.rotate(b)), centre);
        if hulls.trace(end, end, h).stuck {
            return false;
        }
        let v = self.rotate(forward([p.pitch, p.yaw, 0.]));
        p.pos = end;
        p.vel = self.rotate(p.vel);
        p.pitch = (-v[2]).clamp(-1., 1.).asin().to_degrees().clamp(-89., 89.);
        p.yaw = v[1].atan2(v[0]).to_degrees();
        p.grounded = 0;
        p.teleports = p.teleports.saturating_add(1);
        true
    }
}

pub(super) struct Trigger {
    pub id: i32,
    pub event: Event,
    /// Only for some players: by name, or by what they collected.
    pub need: Option<Filter>,
    /// What it does about the player's name.
    pub calls: Vec<(When, usize)>,
    /// WOSLOC01 left this one out, or did something else with it.
    pub newer: bool,
}
impl Trigger {
    /// Not one that leaves somebody without a name alone.
    pub fn open(&self) -> bool {
        let need = self.need.as_ref().filter(|f| f.newer());
        need.is_none_or(|f| f.met(0, 0))
    }
}
#[cfg(test)]
impl From<(i32, Event)> for Trigger {
    fn from((id, event): (i32, Event)) -> Self {
        Self {
            id,
            event,
            need: None,
            calls: vec![],
            newer: false,
        }
    }
}
type Events = Vec<Trigger>;
pub(super) fn read(
    ents: &[Entity],
    builder: &mut Builder,
    deeds: &mut BTreeMap<usize, Vec<usize>>,
    names: &mut names::Reader,
    moving: &[usize],
) -> Result<(Events, Vec<Door>)> {
    let mut targets = BTreeMap::new();
    let mut frames = BTreeMap::new();
    for e in ents {
        let key = field(e, "targetname");
        if key.is_empty() {
            continue;
        }
        if field(e, "classname") == "linked_portal_door"
            && field(e, "startactive") != "0"
            && let Some(frame) = Frame::read(e)
        {
            frames.insert(key.to_ascii_lowercase(), frame);
        } else if let Some(p) = pose(e) {
            targets.entry(key.to_ascii_lowercase()).or_insert(p);
        }
    }
    let mut events = vec![];
    let mut doors = vec![];
    // The last declared trigger has first touch priority at shared seams.
    for (at, e) in ents.iter().enumerate().rev() {
        let class = field(e, "classname");
        if class == "linked_portal_door" {
            if let Some(&entry) = frames.get(&field(e, "targetname").to_ascii_lowercase())
                && let Some(&exit) = frames.get(&field(e, "partnername").to_ascii_lowercase())
            {
                check(doors.len() < 512, "too many linked portals")?;
                doors.push(Door { entry, exit });
            }
            continue;
        }
        let Some(id) = field(e, "model")
            .strip_prefix('*')
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&id| id != 0)
        else {
            continue;
        };
        let origin = vector(e, "origin").unwrap_or(ZERO);
        let disabled = field(e, "StartDisabled") == "1";
        if moving.contains(&at) {
            continue;
        }
        if matches!(class, "func_wall" | "func_brush" | "func_detail") {
            let solid = field(e, "solidity");
            if solid == "2" || (solid != "1" && !disabled) {
                builder.model(id, origin, None)?;
            }
            continue;
        }
        let flags = field(e, "spawnflags").parse::<u32>().unwrap_or(0);
        let filter = field(e, "filtername");
        if disabled || flags != 0 && flags & 1 == 0 {
            continue;
        }
        let need = if filter.is_empty() {
            None
        } else if let Some(need) = names.filter(filter, 0) {
            Some(need)
        } else {
            continue;
        };
        let calls = names.take(at);
        let event = (|| -> Result<Option<Event>> {
            Ok(Some(match class {
                // Momentum's teleport has the same fields and two more forms. The
                // one that waits until you leave is not supported: no map in our
                // collection has it.
                "trigger_momentum_teleport"
                    if set(e, "TeleportOnEndTouch", "teleportonendtouch") =>
                {
                    return Ok(None);
                }
                "trigger_teleport" | "trigger_momentum_teleport" => {
                    let landmark = targets
                        .get(&field(e, "landmark").to_ascii_lowercase())
                        .map(|p| p.pos);
                    let exit = Exit {
                        mode: number(e, "VelocityMode")
                            .or_else(|| number(e, "velocitymode"))
                            .unwrap_or(0.) as i32,
                        speed: number(e, "SetSpeed")
                            .or_else(|| number(e, "setspeed"))
                            .unwrap_or(0.),
                        snap: field(e, "snapvelocitytodestangles") != "0",
                        turn: if landmark.is_none() {
                            flags & 32 == 0
                        } else {
                            field(e, "UseLandmarkAngles") == "1"
                                || field(e, "uselandmarkangles") == "1"
                        },
                    };
                    match targets.get(&field(e, "target").to_ascii_lowercase()) {
                        Some(&dest) => Event::Teleport {
                            dest,
                            landmark,
                            mode: exit.mode,
                            speed: exit.speed,
                            snap: exit.snap,
                            turn: exit.turn,
                        },
                        // A target of its own comes first.
                        None if class == "trigger_momentum_teleport"
                            && set(e, "ProgressTeleport", "progressteleport") =>
                        {
                            Event::Back(exit)
                        }
                        None => return Ok(None),
                    }
                }
                // From the middle of the trigger, wherever someone enters it, and
                // without their speed. They keep looking the same way.
                "trigger_teleport_relative" => {
                    let Some(offset) = vector(e, "TeleportOffset").or(vector(e, "teleportoffset"))
                    else {
                        return Ok(None);
                    };
                    Event::Teleport {
                        dest: Player {
                            pos: add(builder.middle(id, origin)?, offset),
                            eye: 64.,
                            ..Default::default()
                        },
                        landmark: None,
                        mode: 1,
                        speed: 0.,
                        snap: false,
                        turn: false,
                    }
                }
                "trigger_momentum_progress" => {
                    let name = field(e, "teleport_destination").to_ascii_lowercase();
                    let Some(&dest) = targets.get(&name) else {
                        return Ok(None);
                    };
                    Event::Progress(dest)
                }
                "trigger_push" => Event::Push(scale(
                    forward(vector(e, "pushdir").unwrap_or(ZERO)),
                    number(e, "speed").unwrap_or(0.),
                )),
                "trigger_setspeed" => {
                    let mode = |key| number(e, key).unwrap_or(0.) as i32;
                    let value = |key| number(e, key).unwrap_or(0.);
                    // Mode 0 alone has a direction of its own. Every other one
                    // keeps the way the rider is going, and leaves it to them.
                    let own = mode("HorizontalSpeedMode") == 0;
                    let yaw = vector(e, "HorizontalSpeedAngle").unwrap_or(ZERO)[1];
                    Event::Speed {
                        dir: if own { forward([0., yaw, 0.]) } else { ZERO },
                        across: if own {
                            Gauge::Set(value("HorizontalSpeed"))
                        } else {
                            Gauge::read(mode("HorizontalSpeedMode"), value("HorizontalSpeed"))
                        },
                        // No vertical mode is the same as leaving it alone.
                        upward: Gauge::read(mode("VerticalSpeedMode"), value("VerticalSpeed")),
                    }
                }
                _ => match deeds.remove(&at) {
                    Some(deeds) => Event::Deeds(deeds),
                    None => return Ok(None),
                },
            }))
        })()?;
        let Some(event) = event.or_else(|| (!calls.is_empty()).then(|| Event::Deeds(vec![])))
        else {
            continue;
        };
        check(events.len() < 16384, "too many local triggers")?;
        builder.model(id, origin, Some(events.len()))?;
        let newer = match event {
            Event::Teleport { .. } => class != "trigger_teleport",
            Event::Progress(_) | Event::Back(_) => true,
            Event::Speed { dir, upward, .. } => {
                dir == ZERO || matches!(upward, Gauge::AtLeast(_) | Gauge::AtMost(_))
            }
            _ => false,
        };
        events.push(Trigger {
            id: id as i32,
            event,
            need,
            calls,
            newer,
        });
    }
    Ok((events, doors))
}
fn arrive(p: &mut Player, carry: &mut V, dest: Player, landmark: Option<V>, exit: Exit) {
    let Exit {
        mode,
        speed,
        snap,
        turn,
    } = exit;
    p.grounded = 0;
    p.teleports = p.teleports.saturating_add(1);
    // Feet-origin teleports lift one unit to clear the floor.
    // Landmark seams instead carry the offset and velocity.
    p.pos = if let Some(reference) = landmark {
        add(dest.pos, sub(p.pos, reference))
    } else {
        add(dest.pos, [0., 0., 1.])
    };
    if turn {
        p.pitch = 0.;
        p.yaw = dest.yaw;
        if snap {
            let mut v = scale(forward([0., p.yaw, 0.]), p.speed());
            v[2] = p.vel[2];
            p.vel = v;
        }
    }
    if landmark.is_none() {
        if mode != 0 {
            *carry = ZERO;
        }
        p.vel = match mode {
            1 => ZERO,
            2 => [0., 0., p.vel[2].min(0.)],
            3 => scale(
                forward([dest.pitch, dest.yaw, 0.]),
                if speed > 0. {
                    speed
                } else {
                    dot(p.vel, p.vel).sqrt()
                },
            ),
            _ => p.vel,
        };
    }
}
impl Surf {
    /// Which rules recordings on this map go by, see local_tape.rs. Speed pads
    /// were once sent along their own angle on every map, and Momentum's and
    /// relative teleports did nothing. Later, triggers that ask for a player's
    /// name did nothing, and terrain only held from above. Where none of that
    /// was wrong, the first rules are still right.
    pub(crate) fn rules(&self) -> usize {
        let newer = |t: &Trigger| t.need.as_ref().is_some_and(Filter::newer);
        if self.events.iter().any(newer) {
            2
        } else if self.hulls.solid_terrain() {
            3
        } else {
            usize::from(self.events.iter().any(|t| t.newer))
        }
    }
    pub(super) fn triggers(&mut self, from: V, p: &mut Player, h: f32, cmd: &Cmd) {
        self.contacts.clear();
        if cmd.noclip != 0 && cmd.jump != 0 {
            return;
        }
        if self
            .doors
            .iter()
            .any(|door| door.cross(from, p, h, &self.hulls))
        {
            return;
        }
        std::mem::swap(&mut self.touched, &mut self.left);
        self.hulls.events(p.pos, h, &mut self.touched);
        let collected = self.logic.state.collected;
        let name = self.names.state.name;
        self.names
            .touch(&self.touched, &self.events, collected, cmd.dt, self.landed);
        let met = |i: &usize| {
            let need = self.events[*i].need.as_ref();
            need.is_none_or(|need| need.met(name, collected))
        };
        self.touched.retain(met);
        // Before a teleport ends the round for the others.
        for idx in &self.touched {
            if self.left.contains(idx) {
                continue;
            }
            match &self.events[*idx].event {
                Event::Deeds(deeds) => self.logic.touch(deeds),
                Event::Progress(_) => self.progress = Some(*idx),
                _ => {}
            }
        }
        for &idx in &self.touched {
            let Trigger { id, event: e, .. } = &self.events[idx];
            if cmd.noclip != 0 && matches!(e, Event::Push(_) | Event::Speed { .. }) {
                continue;
            }
            self.contacts.push(*id);
            match *e {
                Event::Deeds(_) | Event::Progress(_) => {}
                Event::Back(exit) => {
                    let last = self.progress.map(|i| &self.events[i].event);
                    if let Some(&Event::Progress(dest)) = last {
                        arrive(p, &mut self.carry, dest, None, exit);
                        break;
                    }
                }
                Event::Teleport {
                    dest,
                    mode,
                    speed,
                    snap,
                    turn,
                    landmark,
                } => {
                    let exit = Exit {
                        mode,
                        speed,
                        snap,
                        turn,
                    };
                    arrive(p, &mut self.carry, dest, landmark, exit);
                    break;
                }
                Event::Speed {
                    dir,
                    across,
                    upward,
                } => {
                    let speed = p.speed();
                    let way = if dir != ZERO {
                        dir
                    } else if speed > 0. {
                        [p.vel[0] / speed, p.vel[1] / speed, 0.]
                    } else {
                        forward([0., p.yaw, 0.])
                    };
                    if across != Gauge::Keep {
                        let speed = across.of(speed);
                        p.vel[0] = way[0] * speed;
                        p.vel[1] = way[1] * speed;
                    }
                    p.vel[2] = upward.of(p.vel[2]);
                }
                // Continuous push is a carrier for the next move, not
                // an extra full velocity impulse on the contact tick.
                Event::Push(push) => self.carry = push,
            }
        }
    }
}
