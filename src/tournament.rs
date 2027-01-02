// SPDX-License-Identifier: GPL-2.0-or-later
//! A cup outlives each Game and GPU scene. Only a confirmed directory activity
//! acknowledges a load, never a request, download or failed map transition.
//!
//! It outlives the connection too. Without one the race goes on here, and the
//! next connection of the same person takes the kept place up again.
mod live;
mod race;
mod show;
use crate::{console::Console, play::Game, social::Room};
use std::time::{Duration, Instant};
use surf_rooms::{
    Client,
    cup::{Action, Match, Phase, Snapshot},
};

// The server keeps a place this long.
const HOLD: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
pub struct Session {
    /// Room, round and map. A map can be replaced before its round starts.
    key: Option<(u32, u8, u8)>,
    /// My number on the current connection.
    me: u32,
    lost: Option<Instant>,
    refused: bool,
    phase: Phase,
    entered: Option<Instant>,
    requested: bool,
    loaded: bool,
    active: bool,
    watch: bool,
    racing: bool,
    attempts: race::Attempts,
    live: live::Inputs,
    show: show::Show,
}
fn launched(m: &Match) -> bool {
    !matches!(m.phase, Phase::Lobby | Phase::Veto | Phase::Locked)
}
fn key(m: &Match) -> Option<(u32, u8, u8)> {
    Some((m.id, m.round, *m.schedule.get(usize::from(m.round))?))
}
fn playing(s: &Snapshot) -> Option<&Match> {
    s.room.as_ref().filter(|m| launched(m))
}

pub fn ready(c: &mut Console) -> bool {
    let Some(b) = c.browser.as_mut() else {
        return false;
    };
    let Some(s) = &b.cup.snapshot else {
        return false;
    };
    let Some(m) = &s.room else {
        return false;
    };
    if m.phase == Phase::Warmup
        && m.rider(s.me)
            .is_some_and(|p| p.seated && !p.out && p.loaded && !p.ready)
    {
        let cmd = s.command(Action::Ready);
        if !b.cup.pending.contains(&cmd) {
            b.cup.pending.push_back(cmd);
        }
    } else {
        c.log("Ready is for seated racers during warmup.");
    }
    true
}

pub fn spectator(s: &Snapshot) -> bool {
    playing(s)
        .and_then(|m| m.rider(s.me))
        .is_some_and(|p| !p.seated || p.out)
}

impl Session {
    /// Once per simulated tick, also while the connection is down.
    pub fn tick(&mut self, g: &mut Game, c: &mut Console, now: Instant) {
        let view = g.cup_view.take();
        if !self.racing {
            return;
        }
        let verified = c
            .browser
            .as_deref()
            .and_then(|b| b.cup.snapshot.as_ref())
            .is_some_and(|s| s.verified);
        if verified {
            if let Some(view) = view {
                self.live.sample(g, view, now);
            }
        } else {
            let online = self.lost.is_none();
            self.attempts
                .observe(g, self.phase == Phase::Race, online, now);
        }
    }
    /// The connection is down, but the place is kept and the game goes on.
    pub fn holding(&self) -> bool {
        self.lost.is_some()
    }
    pub fn frozen(&self) -> bool {
        // Without a connection nobody says GO. The next one puts us back at
        // the start anyway.
        self.watch || self.active && self.phase == Phase::Countdown && !self.holding()
    }
    pub fn hide_local(&self) -> bool {
        self.watch || self.active && matches!(self.phase, Phase::Results | Phase::Winner)
    }
    pub fn hidden(&self) -> Option<u32> {
        self.show.hidden
    }
    pub fn caption(&self) -> &str {
        if self.lost.is_some() {
            "Connection lost. Reconnecting, your place is kept."
        } else if self.racing && self.live.stray {
            "This run does not count. Restart to race again."
        } else {
            &self.show.caption
        }
    }
    pub fn hud(&self) -> bool {
        self.active
    }

    pub fn frame(&mut self, room: &Room, g: &mut Game, c: &mut Console, now: Instant) {
        let client = room.client().filter(|_| room.connected());
        let snap = client.and_then(Client::cup);
        if snap.is_none()
            && self.key.is_some()
            && room.returning()
            && now.saturating_duration_since(*self.lost.get_or_insert(now)) < HOLD
        {
            return;
        }
        let was_lost = self.lost.take().is_some();
        if let Some(b) = c.browser.as_mut() {
            b.cup_update(snap);
            b.cup_standings(
                client.and_then(Client::standings),
                client.and_then(Client::name_refused),
            );
            if let (Some(client), Some(s)) = (client, snap) {
                while let Some(cmd) = b.cup.pending.front() {
                    let current = s.room.as_ref().map_or((0, 0), |m| (m.id, m.round));
                    if (cmd.room, cmd.round) == current && !client.cup_send(cmd.clone()) {
                        break;
                    }
                    b.cup.pending.pop_front();
                }
            } else {
                b.cup.pending.clear();
            }
        }
        let Some((s, m)) = snap.and_then(|s| Some((s, playing(s)?))) else {
            if self.key.is_some() {
                *self = Self::default();
                g.cup_stray = false;
                c.set_spectating(false);
                if snap.is_some_and(|s| s.room.is_some()) {
                    c.show_browser();
                } else if was_lost {
                    c.load_failed("Your tournament is over, or the server let your place go.");
                }
            }
            return;
        };
        let Some(me) = m.rider(s.me) else {
            return;
        };
        let Some(wanted) = m.current() else {
            return;
        };
        if self.key != key(m) {
            *self = Self {
                key: key(m),
                me: s.me,
                ..Self::default()
            };
            g.cup_stray = false;
            c.set_spectating(false);
            // After a game restart the casual numbers go on where they were.
            self.attempts.reconnected(s.resume, false);
        } else if self.me != s.me {
            self.me = s.me;
            self.loaded = false;
            self.live.reconnected();
            self.attempts
                .reconnected(s.resume, me.attempt != 0 && me.attempt == s.resume);
        }
        let on_map = c.level.eq_ignore_ascii_case(&wanted.id);
        if g.quit
            && g.change.is_some()
            && (self.active
                || !g
                    .change
                    .as_ref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&wanted.id)))
        {
            g.change = None;
            g.quit = false;
            c.load_failed("Leave the tournament before changing maps.");
        }
        if !on_map || g.course.is_none() {
            if !self.requested && !g.quit {
                self.requested = true;
                // The server provides only a slug, never a URL. Missing levels
                // require an explicit Get & play through the trusted catalogue.
                let name = crate::maps::name(&wanted.id);
                let timed = c
                    .browser
                    .as_deref()
                    .and_then(|b| b.cup_map(&wanted.id))
                    .is_none_or(|v| v.installed && v.timed.contains(&(0, 0)));
                if timed
                    && !on_map
                    && let Ok(name) = name
                {
                    if let Some(b) = c.browser.as_mut() {
                        b.pending_join = None;
                        b.story.pending = None;
                        b.start_map = None;
                    }
                    g.change = Some(name);
                    g.quit = true;
                } else {
                    c.show_browser();
                    if let Some(b) = c.browser.as_mut() {
                        b.cup_missing(&wanted.id);
                    }
                }
            }
            return;
        }
        let client = client.unwrap();
        let activity = client.activity();
        if !client.map_acknowledged()
            || activity.map != wanted.id
            || c.browser.as_ref().and_then(|b| b.current_build) != Some(activity.build)
        {
            return;
        }
        if m.build.is_some_and(|build| build != activity.build) {
            if !std::mem::replace(&mut self.refused, true) {
                c.load_failed("Your copy of this map is different. Download it again.");
                // Tell the referee. It may choose a map that everyone has.
                client.cup_send(s.command(Action::Loaded));
            }
            self.racing = false;
            return;
        }
        if !self.active {
            self.active = true;
            c.picker.open = false;
            c.picker.launch = false;
            c.release();
        }
        self.watch = spectator(s);
        c.set_spectating(self.watch);
        // On every connection, and also when the round is already running.
        if !self.watch && !self.loaded && !matches!(m.phase, Phase::Results | Phase::Winner) {
            self.loaded = client.cup_send(s.command(Action::Loaded));
        }
        if self.phase != m.phase {
            let was_result = self.phase == Phase::Results;
            self.phase = m.phase;
            if !was_result || m.phase != Phase::Winner {
                self.entered = Some(now);
            }
            self.show.change(m, s.me, was_result);
            if matches!(m.phase, Phase::Countdown | Phase::Race) && !self.watch {
                c.release();
                g.gamepad.release();
                if let Err(reason) = g.cup_start() {
                    c.log(&format!("Tournament start: {reason}"));
                }
            }
        }
        let was = self.racing;
        self.racing =
            !self.watch && (m.phase == Phase::Race || m.phase == Phase::LastRun && me.chasing);
        if !self.racing {
            if was {
                g.cup_stray = false;
            }
            return;
        }
        if m.phase == Phase::Race
            && let Some(received) = c.browser.as_deref().map(|b| b.cup.received)
        {
            let gone = Duration::from_secs(m.seconds.into())
                .saturating_sub(Duration::from_millis(m.remaining_ms.into()));
            if let Some(go) = received.checked_sub(gone) {
                self.live.sync(go);
            }
        }
        if g.noclip || g.watching() || g.finder.observing() {
            self.tick(g, c, now);
        }
        if s.verified {
            self.live.confirm(g, s.resume, s.resync);
        }
        // The referee must hear about this map first, on the same stream.
        if self.loaded {
            let send = |action| client.cup_send(s.command(action));
            if s.verified {
                self.live.flush(send);
            } else {
                self.attempts.flush(send);
            }
        }
    }
    pub fn admission(
        &self,
        next: &str,
        client: &Client,
        build: [u8; 32],
    ) -> crate::pack::Result<()> {
        if let Some(mine) = self.key {
            let current = client.cup().and_then(playing);
            crate::pack::check(
                current.is_some_and(|m| {
                    Some(mine) == key(m)
                        && m.current().is_some_and(|v| v.id.eq_ignore_ascii_case(next))
                        && m.build.is_none_or(|v| v == build)
                }),
                "Tournament or map build changed during load",
            )?;
        }
        Ok(())
    }
}
