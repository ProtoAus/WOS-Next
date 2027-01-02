// SPDX-License-Identifier: GPL-2.0-or-later
//! Tournament directory, pool editor, veto and locked schedule.
use super::*;
use crate::console::browser::tournament::{Button, Menu, PAGE, Panel};
use surf_rooms::cup::{Action, Map, Match, Phase, Presence, Rider};
mod ranks;
pub(in crate::ui) use ranks::medal_ink;

fn phase(p: Phase) -> &'static str {
    match p {
        Phase::Lobby => "Setting up",
        Phase::Veto => "Map veto",
        Phase::Locked => "Maps locked",
        Phase::Loading => "Loading",
        Phase::Warmup => "Warmup",
        Phase::Countdown => "Get ready",
        Phase::Race => "Racing",
        Phase::LastRun => "Last run",
        Phase::Results => "Results",
        Phase::Winner => "Final standings",
    }
}
fn verb(m: &Match) -> &'static str {
    if m.decisions.len() < m.order.len() {
        "Ban"
    } else {
        "Pick"
    }
}
fn role(r: &Rider, m: &Match) -> String {
    let state = if r.out {
        "Out"
    } else if !r.seated {
        "Watching"
    } else if r.presence == Presence::Away {
        "Reconnecting"
    } else if r.presence == Presence::Left {
        "Left"
    } else if m.phase == Phase::Veto && m.turn() == Some(r.id) {
        verb(m)
    } else if m.phase == Phase::Loading && !r.loaded {
        "Loading"
    } else if m.phase == Phase::Warmup && r.ready {
        "Ready"
    } else if r.chasing {
        "Last run"
    } else if r.best != 0 {
        return clock(r.best / 1000);
    } else {
        "Racer"
    };
    if r.id == m.host {
        format!("Host / {state}")
    } else {
        state.into()
    }
}

impl Ui {
    pub(super) fn cup_page(&mut self, b: &Browser, look: Look) {
        let Some(snapshot) = &b.cup.snapshot else {
            return;
        };
        let s = b.layout.scale;
        let header = b.layout.header();
        let p = b.cup_panel();
        if b.page == PAGE {
            self.menu_panel(p.roster, header, look);
            if let Some(m) = &snapshot.room {
                let n = Menu::racers(m);
                self.section(
                    p.roster,
                    header,
                    s,
                    Mark::People,
                    &format!(
                        "{} / {n} racing / {} watching",
                        if snapshot.verified {
                            "Verified"
                        } else {
                            "Casual"
                        },
                        m.riders.len() - n
                    ),
                );
                for (rect, r) in p.riders(m, b.cup.first) {
                    let [x, y, w, h] = rect;
                    let d = (h - 10. * s).min(36. * s);
                    let cy = y + h * 0.5;
                    let mine = r.id == snapshot.me;
                    self.row(rect, mine, false);
                    self.portrait(
                        b,
                        [x + 4. * s, cy - d / 2., d, d],
                        &r.name,
                        b.room_avatar(&r.name),
                    );
                    let tx = x + d + 11. * s;
                    let space = x + w - tx - if b.cup.host() { 83. * s } else { 6. * s };
                    self.clipped(
                        [tx, cy - 2. * s],
                        15. * s,
                        if mine { SEA } else { INK },
                        b.cup_name(r),
                        space,
                    );
                    let mut note = role(r, m);
                    if let Some(e) = b.cup_racer(r.id).and_then(|r| r.entry.as_ref()) {
                        note += &format!("  /  {}", e.rating);
                    }
                    self.clipped(
                        [tx, cy + 15. * s],
                        13. * s,
                        if r.ready && r.seated { MINT } else { DIM },
                        &note,
                        space,
                    );
                }
                self.menu_panel(p.stage, header, look);
                self.cup_stage(b, m, &p);
            } else if let Some(ranks) = b.cup_ranks() {
                self.cup_ranking(b, ranks, &p);
            } else {
                self.section(
                    p.roster,
                    header,
                    s,
                    Mark::Cup,
                    if snapshot.verified {
                        "Tournaments / Verified"
                    } else {
                        "Tournaments / Casual"
                    },
                );
                if snapshot.list.is_empty() {
                    self.empty(
                        p.list,
                        Mark::Cup,
                        "No active tournaments",
                        "Create a tournament to host the first race.",
                        s,
                    );
                }
                for (i, item) in snapshot
                    .list
                    .iter()
                    .skip(b.cup.first)
                    .take(p.rows)
                    .enumerate()
                {
                    let rect = row(p.list, i, p.rows);
                    let [x, y, w, h] = rect;
                    self.row(rect, false, b.hover == Hit::Cup(Button::Watch(item.id)));
                    let cy = y + h / 2.;
                    let d = 40. * s;
                    self.portrait(
                        b,
                        [x + 10. * s, cy - d / 2., d, d],
                        &item.host,
                        b.room_avatar(&item.host),
                    );
                    let tx = x + 62. * s;
                    let title = format!(
                        "{}  /  {}  {}",
                        b.display_name(&item.host),
                        phase(item.phase),
                        item.map
                    );
                    let counts = format!("{} racing   /   {} watching", item.racers, item.viewers);
                    self.clipped([tx, cy - 2. * s], 17. * s, INK, &title, w - 157. * s);
                    self.label(tx, cy + 18. * s, 14. * s, DIM, &counts);
                }
            }
        }
        for (button, rect) in b.cup_buttons() {
            let (label, active) = match button {
                Button::Watch(id) if b.page == 0 => {
                    let Some(item) = snapshot.list.iter().find(|item| item.id == id) else {
                        continue;
                    };
                    let verb = if item.seat { "Rejoin" } else { "Watch" };
                    (format!("{verb} cup / {}", b.display_name(&item.host)), true)
                }
                Button::Watch(id) => {
                    let seat = snapshot.list.iter().any(|l| l.id == id && l.seat);
                    (if seat { "Rejoin" } else { "Watch" }.into(), true)
                }
                Button::Return => ("Return to tournament".into(), true),
                Button::Create => ("Create tournament".into(), true),
                Button::Leave => ("Leave".into(), false),
                Button::Scroll(next) => (if next { ">" } else { "<" }.into(), false),
                Button::Seat(_, seat) => (if seat { "Seat" } else { "Unseat" }.into(), seat),
                Button::Seconds(value) => {
                    let seconds = b.cup.settings(b.cup.room().unwrap()).0;
                    (format!("{} min", value / 60), value == seconds)
                }
                Button::Tier(mask) => {
                    let tiers = b.cup.settings(b.cup.room().unwrap()).1;
                    let label = format!("T{}", mask.trailing_zeros() + 1);
                    (label, tiers & mask == mask)
                }
                Button::Ranks(open) => (if open { "Rankings" } else { "Back" }.into(), open),
                Button::Name => ("Change name".into(), true),
                Button::Primary | Button::Map(_) => continue,
            };
            self.menu_chip(b, Hit::Cup(button), rect, &label, active);
            if b.cup.focus == Some(button) {
                let [x, y, w, h] = rect;
                self.rect(x + 3., y + h - 3., w - 6., 2., 1., SEA);
            }
        }
    }
    fn cup_stage(&mut self, b: &Browser, m: &Match, p: &Panel) {
        let cup = &b.cup;
        let s = b.layout.scale;
        let (seconds, tiers, pool) = cup.settings(m);
        let title = match m.phase {
            Phase::Lobby => format!(
                "Map pool  /  {}:{:02} per round",
                seconds / 60,
                seconds % 60
            ),
            Phase::Veto => format!(
                "{} one map  /  Turn {} of {}",
                verb(m),
                m.decisions.len() + 1,
                2 * m.order.len()
            ),
            Phase::Locked => "Maps locked  /  Race order".into(),
            _ => format!("{}  /  Round {}", phase(m.phase), usize::from(m.round) + 1),
        };
        self.section(p.stage, b.layout.header(), s, Mark::Cup, &title);
        if m.phase == Phase::Lobby && !cup.host() {
            let allowed = (0..10)
                .filter(|i| tiers & (1 << i) != 0)
                .map(|i| format!("T{}", i + 1))
                .collect::<Vec<_>>()
                .join("  ");
            self.label(p.grid[0], p.grid[1] - 48. * s, 16. * s, SEA, &allowed);
            self.label(
                p.grid[0],
                p.grid[1] - 17. * s,
                15. * s,
                DIM,
                if b.cup.snapshot.as_ref().is_some_and(|s| s.verified) {
                    "Server judges live movement inputs."
                } else {
                    "Casual: racers report their own times."
                },
            );
        }
        if m.phase == Phase::Winner && self.cup_podium(b, m, p.grid) {
            // The maps are history. Who won is what people want to see now.
        } else if matches!(m.phase, Phase::Lobby | Phase::Veto) {
            if pool.is_empty() {
                self.empty(
                    p.grid,
                    Mark::Map,
                    "No timed Surf maps",
                    "Try more tiers or refresh the catalogue with F5.",
                    s,
                );
            }
            for (i, map) in pool.iter().enumerate() {
                self.cup_card(b, m, map, i, p.card(i, pool.len()));
            }
        } else {
            for (i, &idx) in m.schedule.iter().enumerate() {
                if let Some(map) = pool.get(idx as usize) {
                    self.cup_card(b, m, map, i, p.card(i, m.schedule.len()));
                }
            }
        }
        let n = Menu::racers(m);
        let status = match m.phase {
            Phase::Lobby if !m.note.is_empty() => m.note.clone(),
            Phase::Lobby => format!(
                "{} maps  /  Need {} for {} racers{}",
                pool.len(),
                2 * n.max(2),
                n.max(2),
                if cup.host() {
                    "    Click a map to reroll"
                } else {
                    ""
                }
            ),
            Phase::Veto if cup.my_turn(m) => {
                "YOUR TURN  /  Choose a map  /  Auto-choice at zero".into()
            }
            Phase::Veto => {
                let who = m
                    .turn()
                    .and_then(|id| m.rider(id))
                    .map_or("Next racer", |r| b.cup_name(r));
                format!(
                    "{who} to {}  /  Auto-choice at zero",
                    verb(m).to_ascii_lowercase()
                )
            }
            Phase::Warmup => {
                let racers = m.riders.iter().filter(|r| r.racing());
                let total = racers.clone().count();
                let ready = racers.filter(|r| r.ready).count();
                format!(
                    "{ready}/{total} ready  /  Countdown starts when all ready or time runs out"
                )
            }
            _ if !m.note.is_empty() => m.note.clone(),
            _ => m.current().map_or_else(String::new, |map| {
                format!("{}  /  {} s per round", map.id, seconds)
            }),
        };
        self.clipped(
            [p.status[0], mid(p.status, 15. * s)],
            15. * s,
            if cup.my_turn(m) { MINT } else { INK },
            &status,
            p.status[2],
        );
        let primary = cup.primary(m);
        let prompt = match primary {
            Some(Action::Begin) => "Begin veto".into(),
            Some(Action::Launch) => "Start tournament".into(),
            Some(Action::Ready) => "Ready".into(),
            Some(Action::Choose { index, .. }) => {
                format!("{} {}", verb(m), m.pool[index as usize].id)
            }
            _ => match m.phase {
                Phase::Lobby if !cup.host() => "Waiting for host",
                Phase::Lobby if n < 2 => "Seat at least two racers to begin",
                Phase::Lobby if pool.len() < 2 * n => "Add more tiers to begin",
                Phase::Lobby => "Saving settings...",
                Phase::Veto if cup.sending => "Sending...",
                Phase::Veto if cup.my_turn(m) => "Choose a map",
                Phase::Veto => "Waiting for the next choice",
                Phase::Locked => "Waiting for host to start",
                Phase::Warmup if m.rider(cup.me()).is_some_and(|r| r.seated && r.ready) => {
                    "Ready  /  Waiting for racers"
                }
                Phase::Winner => "Tournament complete",
                _ => phase(m.phase),
            }
            .into(),
        };
        if primary.is_some() {
            self.menu_chip(b, Hit::Cup(Button::Primary), p.primary, &prompt, true);
            if cup.focus == Some(Button::Primary) {
                let [x, y, w, h] = p.primary;
                self.rect(x + 4., y + h - 5., w - 8., 2., 1., INK);
            }
        } else {
            let [x, y, w, h] = p.primary;
            self.rect(x, y, w, h, 6., WELL);
            self.text(
                x + w / 2.,
                mid(p.primary, 16. * s),
                16. * s,
                if cup.my_turn(m) { MINT } else { DIM },
                &prompt,
                false,
                true,
            );
        }
    }
    fn cup_card(&mut self, b: &Browser, m: &Match, map: &Map, i: usize, rect: Rect) {
        let [x, y, w, h] = rect;
        let s = b.layout.scale;
        let scheduled = !matches!(m.phase, Phase::Lobby | Phase::Veto);
        let button = Button::Map(i);
        let hot = b.hover == Hit::Cup(button) || b.cup.focus == Some(button);
        let chosen = if scheduled {
            m.round as usize == i
        } else {
            b.cup.selected == Some(i)
        };
        self.rect(
            x,
            y,
            w,
            h,
            6.,
            if chosen {
                SEA
            } else if hot {
                INK
            } else {
                SELECTED
            },
        );
        let image = [x + 2., y + 2., w - 4., h - 4.];
        if let Some(slot) = b.cup_map(&map.id).and_then(|map| b.tile(map)) {
            self.menu_image(image, slot, 5.);
        } else {
            self.rect(x + 2., y + 2., w - 4., h - 4., 5., WELL);
            if h > 70. * s {
                self.mark(
                    Mark::Wave,
                    [x + w * 0.5, y + h * 0.44],
                    32. * s,
                    alpha(tier_colour(map.tier), 0.65),
                );
            }
        }
        let (badge, colour) = if scheduled {
            if i + 1 == m.schedule.len() {
                ("Reserve".into(), GOLD)
            } else {
                (format!("Round {}", i + 1), SEA)
            }
        } else if let Some(turn) = m.decisions.iter().position(|&index| index as usize == i) {
            if turn < m.order.len() {
                self.rect(x + 2., y + 2., w - 4., h - 4., 5., [0.02, 0.03, 0.05, 0.72]);
                ("Banned".into(), GOLD)
            } else {
                (format!("Pick {}", turn + 1 - m.order.len()), MINT)
            }
        } else if m.bad & (1 << i) != 0 && m.pool.get(i) == Some(map) {
            ("Not on server".into(), GOLD)
        } else {
            (format!("T{}", map.tier), tier_colour(map.tier))
        };
        let shade = [0.018, 0.035, 0.065, 0.90];
        let bw = self.width(13. * s, &badge) + 12. * s;
        self.rect(x + 4., y + 4., bw, 18. * s, 4., shade);
        self.label(x + 4. + 6. * s, y + 4. + 14. * s, 13. * s, colour, &badge);
        self.rect(x + 2., y + h - 23. * s, w - 4., 21. * s, 3., shade);
        let name = map.id.strip_prefix("surf_").unwrap_or(&map.id);
        self.clipped(
            [x + 6. * s, y + h - 7. * s],
            14. * s,
            INK,
            name,
            w - 12. * s,
        );
    }
    /// Draw only the clock and travelling highlight after the cached quads.
    pub(crate) fn cup_overlay(&mut self, b: &Browser, t: f32) {
        if b.page != PAGE || b.account.open || b.drawer() {
            return;
        }
        let Some(m) = b.cup.room() else { return };
        let p = b.cup_panel();
        if m.remaining_ms > 0 || m.phase == Phase::Veto {
            let ms =
                u128::from(m.remaining_ms).saturating_sub(b.cup.received.elapsed().as_millis());
            let left = ms.div_ceil(1000);
            let size = 19. * b.layout.scale;
            self.align_right(
                p.timer[0] + p.timer[2],
                mid(p.timer, size),
                size,
                if left <= 5 { GOLD } else { SEA },
                &format!("{}:{:02}", left / 60, left % 60),
            );
        }
        if b.cup.my_turn(m) || b.cup.primary(m).is_some() {
            let [x, y, w, h] = p.primary;
            let green = [0.27, 1., 0.55, 1.];
            let perimeter = 2. * (w + h);
            let start = (t * 0.5).fract() * perimeter;
            let mut offset = 0.;
            for (a, dir, length) in [
                ([x, y], [1., 0.], w),
                ([x + w, y], [0., 1.], h),
                ([x + w, y + h], [-1., 0.], w),
                ([x, y + h], [0., -1.], h),
            ] {
                let point = |d: f32| [a[0] + dir[0] * d, a[1] + dir[1] * d];
                self.stroke([a, point(length)], 2., alpha(green, 0.5));
                for head in [start - perimeter, start] {
                    let lo = (head - offset).max(0.);
                    let hi = (head - offset + 0.17 * perimeter).min(length);
                    if hi > lo {
                        self.stroke([point(lo), point(hi)], 3., green);
                    }
                }
                offset += length;
            }
        }
    }
}
