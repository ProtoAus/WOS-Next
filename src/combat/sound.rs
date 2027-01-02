// SPDX-License-Identifier: GPL-2.0-or-later
//! What a match sounds like. Two snapshots in, the sounds between them out:
//! the loudness, the pitch and the distances are those of the old game. A hit
//! close by is a crack; the further off, the more of it is bass.
use super::{Shot, V, add, dot, length, scale, sub};
use crate::audio::arena::{Heard, Take};
use surf_rooms::arena::{Flight, Kind, Mode, Object, Phase, Rider, Snapshot, Weapon};

/// Share of a hit that reaches the walls: enough to hear how large the place
/// is, and always well under the hit itself. Only hits and what they do to
/// somebody ring; everything else is heard dry, or it all runs together.
const HALL: f32 = 0.2;
const DRY: f32 = 0.;

fn bearing(ear: &Shot, at: V) -> (f32, f32) {
    let d = sub(at, ear.eye);
    let far = length(d);
    let (sin, cos) = ear.yaw.to_radians().sin_cos();
    let right = (d[0] * sin - d[1] * cos) / far.max(1.);
    (far, 0.75 * right * (far / 90.).min(1.))
}
/// Gone at 1000 / atten units, in a straight line. Its echo carries on.
#[derive(Clone, Copy)]
struct Source {
    take: Take,
    volume: f32,
    atten: f32,
    pitch: f32,
    echo: f32,
}
impl Source {
    fn at(self, ear: &Shot, at: V) -> Option<Heard> {
        let (far, pan) = bearing(ear, at);
        let direct = self.volume * (1. - far * self.atten * 0.001).max(0.);
        let echo = self.echo * self.volume / (1. + far / 900.);
        (direct > 0.01 || echo > 0.02).then(|| Heard {
            cut: (20_000. * (-far / 1500.).exp()).max(900.),
            ..Heard::new(self.take, direct, pan, self.pitch, echo)
        })
    }
}
fn own(take: Take, volume: f32, pitch: f32, echo: f32) -> Heard {
    Heard::new(take, volume, 0., pitch, echo)
}
/// Never the very same sound twice in a row.
fn vary(ms: u32) -> f32 {
    0.975 + 0.05 * (ms as f32 * 0.618_034).fract()
}

#[derive(Clone, Copy, PartialEq)]
enum Far {
    Knockout,
    Ball,
    Bomb,
    Blast,
}
/// The thump that crosses the whole map, never quieter past 1500 units.
fn far(ear: &Shot, at: V, kind: Far, out: &mut Vec<Heard>) {
    let (d, pan) = bearing(ear, at);
    let k = ((d - 350.) / 1150.).clamp(0., 1.);
    if k <= 0.02 {
        return;
    }
    let mut play = |take, volume: f32, pitch| {
        out.push(Heard::new(
            take,
            volume * k,
            pan,
            pitch,
            0.6 * HALL * volume * k,
        ));
    };
    if kind == Far::Blast {
        play(Take::Thunder, 0.4, 0.60);
    }
    let (thump, crack) = match kind {
        Far::Knockout => (0.9, 0.26),
        Far::Ball => (0.45, 0.13),
        Far::Bomb => (0.6, 0.16),
        Far::Blast => (0.9, 0.5),
    };
    let deep = if kind == Far::Blast { 0.38 } else { 0.50 };
    play(Take::Catch, thump, deep);
    play(Take::Impact2, crack, 0.42);
}

pub(super) fn swing(weapon: Weapon) -> Heard {
    let s = swung(weapon);
    own(s.take, s.volume, s.pitch, s.echo)
}
fn swung(weapon: Weapon) -> Source {
    Source {
        take: Take::Swing,
        volume: 0.62,
        atten: 1.,
        pitch: match weapon {
            Weapon::Bat => 1.08,
            Weapon::Stick => 1.,
            Weapon::Lance => 0.86,
        },
        echo: DRY,
    }
}
/// Your own contact, as soon as it is predicted.
pub(super) fn crack(weapon: Weapon, ms: u32) -> Heard {
    let s = cracked(weapon, ms);
    own(s.take, 1., s.pitch, HALL)
}
fn cracked(weapon: Weapon, ms: u32) -> Source {
    let (take, pitch) = match weapon {
        Weapon::Bat => (Take::Bat, 1.),
        Weapon::Stick => (Take::Stick, 1.),
        Weapon::Lance => (Take::Wood, 0.8),
    };
    Source {
        take,
        volume: 0.95,
        atten: 0.8,
        pitch: pitch * vary(ms),
        echo: HALL,
    }
}

/// What you already know of your own swing.
#[derive(Clone, Copy, Default)]
pub(super) struct Own {
    /// The hit already sounded on your prediction.
    pub heard: bool,
    /// How many milliseconds the swing was on your screen before the match
    /// had it: the bat arrives that much sooner.
    pub lead: u32,
}
/// Everything that happened from one snapshot to the next. `late` is for when
/// the match gets to that moment: a hit sounds as the bat arrives, not when
/// it is decided. True: the birds stop, because somebody did not stay dizzy
/// to the end.
pub(super) fn between(
    old: &Snapshot,
    new: &Snapshot,
    me: u32,
    ear: &Shot,
    swing: Own,
    out: &mut Vec<Heard>,
    late: &mut Vec<(u32, Heard)>,
) -> bool {
    let now = new.now_ms;
    let contact = |v: &Rider| {
        let lead = if v.killer == me { swing.lead } else { 0 };
        v.ko_ms + u32::from(v.blow.wait).saturating_sub(lead)
    };
    let mut hush = false;
    let source = |take, volume, atten, pitch, echo| Source {
        take,
        volume,
        atten,
        pitch,
        echo,
    };
    for r in &new.riders {
        let Some(was) = old.rider(r.id).filter(|o| o.life == r.life) else {
            continue;
        };
        let mine = r.id == me;
        let at = add(r.pos, [0., 0., 48.]);
        let play = |out: &mut Vec<Heard>, s: Source| {
            out.extend(if mine {
                Some(own(s.take, s.volume, s.pitch, s.echo))
            } else {
                s.at(ear, at)
            });
        };
        if was.dizzy_until > now && r.dizzy_until == 0 {
            hush = true;
        }
        let died = was.alive && !r.alive;
        if died && new.mode == Mode::Bomb {
            play(out, source(Take::Impact2, 1., 0.3, 0.52, 1.5 * HALL));
            play(out, source(Take::Impact1, 0.8, 0.4, 0.68, HALL));
            play(out, source(Take::Spark, 0.7, 0.5, 0.60, DRY));
            play(out, source(Take::Thunder, 0.55, 0.35, 1.9, HALL));
            far(ear, at, Far::Blast, out);
            continue;
        }
        if died {
            let first = out.len();
            play(out, source(Take::Impact2, 0.7, 0.8, 0.8, HALL));
            far(ear, at, Far::Knockout, out);
            late.extend(out.drain(first..).map(|h| (contact(r), h)));
            continue;
        }
        if !mine && r.swing_ms != 0 && r.swing_ms != was.swing_ms {
            play(out, swung(r.weapon));
        }
        if r.dizzy_until > was.dizzy_until {
            play(out, source(Take::Impact2, 1., 0.8, vary(now), HALL));
            play(
                out,
                source(Take::Birds, if mine { 0.4 } else { 0.85 }, 1., 1., DRY),
            );
            if mine {
                play(out, source(Take::Ring, 0.3, 1., 1., DRY));
            }
        }
        // A blast is credited to whoever sent it, without a second swing.
        let blast = new.mode == Mode::Bomb
            && new
                .riders
                .iter()
                .any(|v| v.killer == r.id && v.ko_ms == r.hit_ms);
        if r.hit_ms != was.hit_ms && r.hit_ms != 0 && !blast {
            let down = new
                .riders
                .iter()
                .find(|v| v.killer == r.id && v.ko_ms == r.hit_ms);
            let first = out.len();
            if !mine {
                play(out, cracked(r.weapon, now));
                if down.is_none() {
                    let bomb = new.mode == Mode::Bomb;
                    far(ear, at, if bomb { Far::Bomb } else { Far::Ball }, out);
                }
            } else if !swing.heard {
                out.push(crack(r.weapon, now));
            }
            if let Some(v) = down {
                late.extend(out.drain(first..).map(|h| (contact(v), h)));
            }
        } else if r.pickup_ms != was.pickup_ms && r.pickup_ms != 0 {
            let grab = r.weapon != was.weapon && r.weapon != Weapon::Bat;
            let take = if grab { Take::Grab } else { Take::Catch };
            play(out, source(take, if mine { 0.8 } else { 0.6 }, 1., 1., DRY));
        }
    }
    let dt = now.saturating_sub(old.now_ms) as f32 * 0.001;
    for o in &new.objects {
        let play = |out: &mut Vec<Heard>, s: Source| out.extend(s.at(ear, o.pos));
        let Some(was) = old.objects.iter().find(|p| p.id == o.id) else {
            if o.kind == Kind::Bomb && o.hot {
                play(out, source(Take::Spark, 0.9, 0.6, 0.70, DRY));
                play(out, source(Take::Thunder, 0.45, 0.5, 2.6, DRY));
            } else if o.kind != Kind::Bomb && o.hot && o.hits > 0 {
                // A hot ball sent back: it catches fire.
                play(out, source(Take::Fire, 1., 0.7, 1., DRY));
            }
            continue;
        };
        let served = |o: &Object| o.state == Flight::Held && o.target == me;
        if o.kind == Kind::Bomb && served(o) && !served(was) {
            out.push(own(Take::Dong, 0.8, 1., DRY));
        }
        if o.kind != Kind::Bomb
            && o.state == Flight::Flying
            && was.state == Flight::Flying
            && was.owner == o.owner
        {
            let turn = add(sub(o.vel, was.vel), [0., 0., 640. * dt]);
            let hard = length(turn);
            if hard > 170. {
                let k = (hard / 900.).min(1.);
                play(
                    out,
                    source(Take::Impact1, 0.6 * k, 1., 1.3 * vary(now), DRY),
                );
            }
        }
    }
    if old.phase != new.phase {
        out.extend(match new.phase {
            Phase::Live => Some(own(Take::Bell, 0.8, 1., DRY)),
            Phase::Result => Some(own(Take::Dong, 0.9, 1., DRY)),
            _ => None,
        });
    } else if new.phase == Phase::Freeze {
        let left = |s: &Snapshot| s.until_ms.saturating_sub(s.now_ms).div_ceil(1000);
        if left(new) != left(old) && (1..=3).contains(&left(new)) {
            out.push(own(Take::Bong, 0.7, 1., DRY));
        }
    }
    hush
}

/// The bomb's heartbeat: one clock for the beep you hear and the flash you
/// see, faster the closer it is to somebody.
#[derive(Default)]
pub(super) struct Beat {
    at: u32,
}
impl Beat {
    fn gap(s: &Snapshot, o: &Object) -> f32 {
        match o.state {
            Flight::Latched => 0.06,
            Flight::Held if s.phase == Phase::Freeze => 0.9,
            Flight::Held => {
                let left = o.deadline_ms.saturating_sub(s.now_ms) as f32 / 3000.;
                0.09 + 0.55 * left.min(1.)
            }
            _ => {
                let mut k = 0.75 * (800. / length(o.vel).max(300.)).powf(1.7);
                if let Some(r) = s.rider(o.target) {
                    let d = length(sub(add(r.pos, [0., 0., r.eye * 0.6]), o.pos));
                    k *= 0.4 + 0.6 * (d / 500.).min(1.);
                }
                k.clamp(0.06, 0.8)
            }
        }
    }
    pub fn step(&mut self, s: &Snapshot, me: u32, ear: &Shot) -> Option<Heard> {
        let o = s.objects.iter().find(|o| o.kind == Kind::Bomb)?;
        let since = s.now_ms.wrapping_sub(self.at) as i32;
        if since >= 0 && (since as f32) < Self::gap(s, o) * 1000. {
            return None;
        }
        self.at = s.now_ms;
        let pitch = if o.state == Flight::Held {
            2.35
        } else {
            1.9 + 0.09 * o.hits.min(10) as f32 + if o.hot { 0.45 } else { 0. }
        };
        let to = sub(ear.eye, o.pos);
        let own = s.rider(me).filter(|r| r.alive).map_or([0.; 3], |r| r.vel);
        let closing = dot(sub(o.vel, own), scale(to, 1. / length(to).max(1.)));
        let bent = (1. / (1. - closing.clamp(-8000., 8000.) / 16_000.)).clamp(0.84, 1.22);
        Source {
            take: Take::Bell,
            volume: 0.8,
            atten: 0.5,
            pitch: pitch * bent,
            echo: DRY,
        }
        .at(ear, o.pos)
    }
    /// 1 on the beep, 0 from 150 ms after it.
    pub fn flash(&self, now: u32) -> f32 {
        (1. - now.wrapping_sub(self.at) as f32 / 150.).clamp(0., 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(mode: Mode, away: f32) -> Snapshot {
        let rider = |id, x| Rider {
            id,
            life: 1,
            alive: true,
            pos: [x, 0., 0.],
            eye: 64.,
            ..Default::default()
        };
        Snapshot {
            mode,
            now_ms: 1000,
            phase: Phase::Live,
            riders: vec![rider(1, 0.), rider(2, away), rider(3, away + 40.)],
            ..Default::default()
        }
    }
    fn hit(away: f32) -> Vec<Heard> {
        let old = pair(Mode::Battle, away);
        let mut new = old.clone();
        new.now_ms = 1030;
        new.riders[1].hit_ms = 1030;
        new.riders[2].alive = false;
        new.riders[2].ko_ms = 1030;
        new.riders[2].killer = 2;
        new.riders[2].blow.wait = 60;
        let ear = Shot {
            eye: [0., 0., 48.],
            ..Default::default()
        };
        let (mut out, mut late) = (vec![], vec![]);
        between(&old, &new, 1, &ear, Own::default(), &mut out, &mut late);
        // Nothing of it before the bat is there.
        assert!(out.is_empty() && late.iter().all(|h| h.0 == 1090));
        // On the screen of whoever swung it that is sooner.
        let own = Own {
            lead: 40,
            heard: false,
        };
        let mut mine = vec![];
        between(&old, &new, 2, &ear, own, &mut out, &mut mine);
        assert!(out.is_empty() && mine.iter().all(|h| h.0 == 1050));
        late.into_iter().map(|h| h.1).collect()
    }
    #[test]
    fn a_hit_turns_from_crack_to_bass_with_distance_and_never_fades_out() {
        let of = |v: &[Heard], t| v.iter().find(|h| h.is(t)).copied();
        let close = hit(150.);
        let crack = of(&close, Take::Bat).unwrap();
        assert!(crack.left > 0.8 && crack.cut > 15_000.);
        assert!((0.1..0.25 * crack.left).contains(&crack.echo));
        assert!(of(&close, Take::Catch).is_none());
        let middle = of(&hit(900.), Take::Bat).unwrap();
        assert!(middle.left < 0.4 * crack.left && middle.cut < crack.cut);
        // Past its own reach the crack is only what the walls send back.
        for away in [1600., 4000., 12_000.] {
            let v = hit(away);
            let bass = of(&v, Take::Catch).unwrap();
            assert!(
                bass.left.max(bass.right) > 0.89 && bass.pitch == 0.5,
                "{away}"
            );
            if let Some(h) = of(&v, Take::Bat) {
                assert!(h.left == 0. && h.echo > 0.02 && h.cut < 7_000.);
            }
        }
    }
    #[test]
    fn only_hits_ring_and_always_under_the_hit_itself() {
        let old = pair(Mode::Battle, 200.);
        let mut new = old.clone();
        new.now_ms = 1030;
        new.phase = Phase::Result;
        new.riders[0].pickup_ms = 1020;
        new.riders[1].swing_ms = 1020;
        let mut out = vec![];
        let own = Own::default();
        between(&old, &new, 1, &Shot::default(), own, &mut out, &mut vec![]);
        assert!(out.len() == 3 && out.iter().all(|h| h.echo == 0.));
        for away in [100., 400., 800., 3000.] {
            for h in hit(away) {
                let loud = h.left.max(h.right);
                assert!(h.echo < 0.35 * loud.max(0.3), "{away} {h:?}");
            }
        }
    }
    #[test]
    fn every_event_sounds_once_and_a_predicted_hit_not_again() {
        let old = pair(Mode::Battle, 200.);
        let mut new = old.clone();
        new.now_ms = 1030;
        new.riders[0].hit_ms = 1030;
        new.riders[1].swing_ms = 1020;
        let ear = Shot::default();
        let count = |old: &Snapshot, new: &Snapshot, heard| {
            let (mut out, mut late) = (vec![], vec![]);
            let own = Own { heard, lead: 0 };
            between(old, new, 1, &ear, own, &mut out, &mut late);
            out.len() + late.len()
        };
        assert_eq!(count(&old, &new, false), 2);
        assert_eq!(count(&old, &new, true), 1);
        assert_eq!(count(&new, &new, false), 0);
        // A respawn is not an event.
        new.riders[1].life = 2;
        new.riders[1].swing_ms = 1025;
        assert_eq!(count(&old, &new, true), 0);
    }
    #[test]
    fn the_bomb_beats_faster_when_it_is_fast_or_close() {
        let mut s = pair(Mode::Bomb, 3000.);
        let bomb = |vel, x| Object {
            id: 9,
            kind: Kind::Bomb,
            state: Flight::Flying,
            target: 2,
            pos: [x, 0., 40.],
            vel: [vel, 0., 0.],
            ..Default::default()
        };
        let mut beats = |vel, x| {
            s.objects = vec![bomb(vel, x)];
            let (mut b, mut n) = (Beat::default(), 0);
            let ear = Shot {
                eye: [x, 50., 40.],
                ..Default::default()
            };
            for ms in (1000..3000).step_by(5) {
                s.now_ms = ms;
                n += b.step(&s, 1, &ear).is_some() as u32;
                assert!(b.flash(ms) >= 0. && b.flash(b.at) == 1.);
            }
            n
        };
        let (slow, fast, close) = (beats(700., 0.), beats(2400., 0.), beats(700., 2900.));
        assert!(
            (2..=4).contains(&slow) && fast > 3 * slow && close > slow,
            "{slow} {fast} {close}"
        );
    }
}
