// SPDX-License-Identifier: GPL-2.0-or-later
//! Camera subjects come from the full directory, before proximity fading. The
//! normal ghost pass still does distance culling and skips a first-person body.
use super::*;
use crate::{rider, scene::Scene, spectator, video::View};

#[derive(Default)]
pub(super) struct Show {
    director: spectator::Director,
    pub(super) hidden: Option<u32>,
    pub(super) caption: String,
    podium: Vec<u32>,
    /// By name: a number changes with every new connection.
    last: Vec<String>,
    knocked: Option<u32>,
    // The eliminated rider stops publishing as soon as they enter spectate.
    // Hold one cosmetic sample for the whole break-apart shot.
    final_pose: Option<surf_rooms::Ghost>,
    released: bool,
    initial: Option<[f32; 2]>,
}
impl Show {
    pub(super) fn change(&mut self, m: &Match, me: u32, was_result: bool) {
        self.hidden = None;
        self.caption.clear();
        if !matches!(m.phase, Phase::Results | Phase::Winner) {
            self.last = m
                .riders
                .iter()
                .filter(|p| p.seated && !p.out)
                .map(|p| p.name.clone())
                .collect();
            return;
        }
        if !was_result {
            let losers = || {
                m.riders
                    .iter()
                    .filter(|r| r.out && self.last.contains(&r.name))
                    .map(|r| r.id)
            };
            self.knocked = losers().find(|&id| id == me).or_else(|| losers().next());
        }
        self.podium = m
            .riders
            .iter()
            .filter(|p| p.seated && !p.out)
            .map(|p| p.id)
            .collect();
        self.podium.sort_by_key(|&id| {
            m.rider(id)
                .map_or(u64::MAX, |p| if p.best == 0 { u64::MAX } else { p.best })
        });
        self.initial = None;
        self.released = false;
    }
}
impl Session {
    pub fn camera(
        &mut self,
        room: &Room,
        g: &Game,
        c: &mut Console,
        view: &mut View,
        scene: &mut Scene,
        now: Instant,
    ) {
        if !self.active {
            return;
        }
        let Some(client) = room.client() else {
            return;
        };
        let Some(s) = client.cup() else {
            return;
        };
        let Some(m) = playing(s) else {
            return;
        };
        let show = &mut self.show;
        show.hidden = None;
        let results = matches!(m.phase, Phase::Results | Phase::Winner);
        if !self.watch && !results {
            return;
        }
        let pose = |id| {
            client
                .peers()
                .find(|p| p.id() == id)
                .and_then(|p| p.follow(now))
        };
        if results {
            let age = now
                .saturating_duration_since(self.entered.unwrap_or(now))
                .as_secs_f32();
            let aim = [g.player.yaw, g.player.pitch];
            let start = *show.initial.get_or_insert(aim);
            if !self.watch
                && age > 1.6
                && !c.captured()
                && (aim != start
                    || ["+forward", "+back", "+moveright", "+moveleft", "+jump"]
                        .iter()
                        .any(|k| c.down(k)))
            {
                show.released = true;
            }
            if show.released {
                return;
            }
            let ko = age < 1.6 && show.knocked.is_some();
            let focus = if ko {
                show.knocked
            } else {
                let next = if m.phase == Phase::Winner {
                    0
                } else {
                    ((age - 1.6).max(0.) / 3.5) as usize
                };
                show.podium.get(next % show.podium.len().max(1)).copied()
            };
            if let Some(id) = focus {
                let subject = if id == s.me {
                    Some((
                        g.feet(g.render_alpha),
                        g.player.yaw,
                        rider::paint(c),
                        c.num("rider_gear") as u8,
                    ))
                } else {
                    let ghost = if ko {
                        show.final_pose = show.final_pose.or_else(|| pose(id));
                        show.final_pose
                    } else {
                        pose(id)
                    };
                    ghost.map(|p| (p.pose.feet, p.pose.yaw, p.paint, p.gear))
                };
                if let Some((feet, yaw, colours, gear)) = subject {
                    spectator::orbit(g, view, feet, age);
                    scene.local_rider(Some(rider::Local::podium(
                        feet, yaw, colours, gear, age, ko,
                    )));
                    scene.debris(None);
                    show.hidden = Some(id);
                    return;
                }
            }
        }
        if self.watch {
            scene.local_rider(None);
            scene.debris(None);
            let subjects = m
                .riders
                .iter()
                .filter(|p| p.seated && !p.out && p.id != s.me)
                .filter_map(|p| Some((p.name.as_str(), pose(p.id)?)))
                .collect::<Vec<_>>();
            show.director.update(c, g, view, &subjects, now);
            show.hidden = show.director.hidden();
            show.caption = show.director.label();
        }
    }
}
