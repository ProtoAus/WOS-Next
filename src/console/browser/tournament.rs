// SPDX-License-Identifier: GPL-2.0-or-later
//! Native unranked cup. Only the host's proposed settings and the local
//! selection are editable here; turns, seats and rounds belong to the relay.
mod layout;
pub mod ranks;
#[cfg(test)]
mod tests;
use super::{Browser, Event, Hit, Mode, catalogue};
pub use layout::{Button, Panel};
use std::{
    collections::{HashSet, VecDeque},
    hash::{BuildHasher, RandomState},
    time::Instant,
};
use surf_rooms::cup::{Action, Command, Map, Match, Phase, ROUND_SECONDS, Snapshot};

pub const PAGE: usize = 4;
pub const ALL: u16 = (1 << 10) - 1;
const MAX_POOL: usize = 16;

pub struct Menu {
    pub snapshot: Option<Snapshot>,
    pub pending: VecDeque<Command>,
    pub received: Instant,
    draft: Option<Draft>,
    /// Maps this server said it cannot run. Never draw those again.
    missing: HashSet<String>,
    pub selected: Option<usize>,
    pub focus: Option<Button>,
    pub first: usize,
    pub sending: bool,
    pub ranks: ranks::Ranks,
}

struct Draft {
    seconds: u16,
    tiers: u16,
    pool: Vec<Map>,
}

fn eligible(m: &catalogue::Map, tiers: u16) -> bool {
    if m.mode != Some(Mode::Surf)
        || !(1..=10).contains(&m.tier)
        || tiers & (1 << (m.tier - 1)) == 0
        || !catalogue::valid(&m.id)
        || m.id.bytes().any(|c| c.is_ascii_uppercase())
    {
        return false;
    }
    #[cfg(feature = "menu-web")]
    if m.public && m.offer.as_ref().is_some_and(|o| o.zoned()) && (!m.installed || m.missing_zone) {
        return true;
    }
    m.installed && m.timed.contains(&(0, 0))
}

impl Draft {
    fn roll(
        &mut self,
        maps: &[catalogue::Map],
        missing: &HashSet<String>,
        replace: Option<usize>,
    ) -> bool {
        // Catalogue IDs are sorted and unique. Draw without replacement, and
        // exclude the old tile too when the host rerolls a single card.
        let mut options: Vec<_> = maps
            .iter()
            .filter(|m| {
                eligible(m, self.tiers)
                    && !missing.contains(&m.id)
                    && (replace.is_none() || !self.pool.iter().any(|p| p.id == m.id))
            })
            .collect();
        let count = options.len().min(MAX_POOL);
        let seed = RandomState::new();
        let mut draw = || {
            let i = seed.hash_one(options.len()) as usize % options.len();
            let m = options.swap_remove(i);
            Map {
                id: m.id.clone(),
                tier: m.tier,
            }
        };
        if let Some(i) = replace {
            if count == 0 {
                return false;
            }
            self.pool[i] = draw();
        } else {
            self.pool = (0..count).map(|_| draw()).collect();
        }
        true
    }
}

impl Menu {
    pub(super) fn new() -> Self {
        Self {
            snapshot: None,
            pending: VecDeque::new(),
            received: Instant::now(),
            draft: None,
            missing: HashSet::new(),
            selected: None,
            focus: None,
            first: 0,
            sending: false,
            ranks: Default::default(),
        }
    }
    pub fn room(&self) -> Option<&Match> {
        self.snapshot.as_ref()?.room.as_ref()
    }
    pub fn me(&self) -> u32 {
        self.snapshot.as_ref().map_or(0, |s| s.me)
    }
    pub fn host(&self) -> bool {
        self.draft.is_some()
    }
    pub fn settings<'a>(&'a self, m: &'a Match) -> (u16, u16, &'a [Map]) {
        if let Some(d) = &self.draft {
            (d.seconds, d.tiers, &d.pool)
        } else {
            (m.seconds, m.tiers, &m.pool)
        }
    }
    pub fn synced(&self, m: &Match) -> bool {
        self.settings(m) == (m.seconds, m.tiers, m.pool.as_slice())
    }
    pub fn racers(m: &Match) -> usize {
        m.riders.iter().filter(|r| r.seated).count()
    }
    pub fn my_turn(&self, m: &Match) -> bool {
        m.phase == Phase::Veto && m.turn() == Some(self.me()) && !self.sending
    }
    pub fn primary(&self, m: &Match) -> Option<Action> {
        let me = self.me();
        match m.phase {
            Phase::Lobby
                if self.host()
                    && self.synced(m)
                    && Self::racers(m) >= 2
                    && m.pool.len() >= 2 * Self::racers(m)
                    && m.bad == 0 =>
            {
                Some(Action::Begin)
            }
            Phase::Veto if self.my_turn(m) => {
                let i = self.selected?;
                (i < m.pool.len() && !m.decisions.contains(&(i as u8))).then_some(Action::Choose {
                    turn: m.decisions.len() as u8,
                    index: i as u8,
                })
            }
            Phase::Locked if m.host == me && m.current().is_some() => Some(Action::Launch),
            Phase::Warmup
                if m.rider(me)
                    .is_some_and(|r| r.seated && !r.out && r.loaded && !r.ready) =>
            {
                Some(Action::Ready)
            }
            _ => None,
        }
    }
    fn send(&mut self, action: Action) {
        if let Some(s) = &self.snapshot {
            self.pending.push_back(s.command(action));
        }
    }
    fn configure(&mut self) {
        if let Some(d) = &self.draft
            && !d.pool.is_empty()
        {
            self.send(Action::Configure {
                seconds: d.seconds,
                tiers: d.tiers,
                pool: d.pool.clone(),
            });
        }
    }
}

impl Browser {
    pub fn cup_update(&mut self, snapshot: Option<&Snapshot>) {
        if self.cup.snapshot.as_ref() == snapshot {
            return;
        }
        let strip = self.cup_strip();
        let old = self.cup.room();
        let room = snapshot.and_then(|s| s.room.as_ref());
        let join = old.map(|m| m.id) != room.map(|m| m.id)
            || snapshot.is_some_and(|s| s.me != self.cup.me());
        let reset = join
            || old.map(|m| (m.phase, m.decisions.len(), m.host))
                != room.map(|m| (m.phase, m.decisions.len(), m.host));
        let failed = snapshot.is_some_and(|s| {
            !s.error.is_empty()
                && self
                    .cup
                    .snapshot
                    .as_ref()
                    .is_none_or(|old| old.error != s.error)
        });
        self.cup.snapshot = snapshot.cloned();
        self.cup.received = Instant::now();
        if join || snapshot.is_none() {
            self.cup.pending.clear();
            self.cup.first = 0;
        }
        if reset || failed {
            self.cup.focus = None;
            self.cup.selected = None;
            self.cup.sending = false;
            self.cup.draft = room
                .filter(|m| m.phase == Phase::Lobby && m.host == self.cup.me())
                .map(|m| Draft {
                    seconds: if ROUND_SECONDS.contains(&m.seconds) {
                        m.seconds
                    } else {
                        300
                    },
                    tiers: if m.tiers & ALL == 0 { 7 } else { m.tiers & ALL },
                    pool: m.pool.clone(),
                });
            if reset {
                self.cup_catalogue();
            }
        }
        self.cup_redraw();
        if join && snapshot.is_some_and(|s| s.room.is_some()) {
            self.go(PAGE);
        } else if self.page == 0 && strip != self.cup_strip() {
            self.save();
            self.restore();
        } else if self.page == 0 || self.page == PAGE {
            self.relayout();
        }
        self.changed();
    }
    pub(super) fn cup_catalogue(&mut self) {
        let cup = &mut self.cup;
        if let Some(d) = &mut cup.draft
            && d.pool.is_empty()
        {
            d.roll(&self.maps, &cup.missing, None);
            cup.configure();
        }
    }
    /// The server does not have some of these maps. Draw others by itself:
    /// the host cannot know which ones it has.
    fn cup_redraw(&mut self) {
        let cup = &mut self.cup;
        let Some(m) = cup.snapshot.as_ref().and_then(|s| s.room.as_ref()) else {
            return;
        };
        if m.bad == 0 || !cup.synced(m) {
            return;
        }
        let bad: Vec<_> = (0..m.pool.len())
            .filter(|i| m.bad & (1 << i) != 0)
            .collect();
        cup.missing
            .extend(bad.iter().map(|&i| m.pool[i].id.clone()));
        let Some(d) = &mut cup.draft else { return };
        for i in bad.into_iter().rev() {
            if !d.roll(&self.maps, &cup.missing, Some(i)) {
                d.pool.remove(i);
            }
        }
        if d.pool.is_empty() {
            self.note = "This server has none of these maps. Try more tiers.".into();
        }
        cup.configure();
    }
    /// Open the exact edition, not a sibling match. Never start a download
    /// from a host-supplied name: the normal Maps button owns consent.
    pub fn cup_missing(&mut self, id: &str) {
        self.mode = Mode::Surf;
        self.query = id.to_owned();
        self.tier = 0;
        self.classes = 0;
        self.installed = false;
        self.go(1);
        if let Some(i) = self
            .visible
            .iter()
            .position(|&index| self.maps[index].id == id)
        {
            self.select(i);
        }
        self.note = format!("Tournament needs {id} with timer. Get & play to join.");
        self.changed();
    }
    pub fn cup_map(&self, id: &str) -> Option<&catalogue::Map> {
        let i = self.maps.binary_search_by(|m| m.id.as_str().cmp(id)).ok()?;
        self.maps.get(i)
    }
    pub(super) fn cup_act(&mut self, button: Button) {
        if self.arena_current.is_some()
            && matches!(button, Button::Create | Button::Watch(_) | Button::Seat(..))
        {
            self.note = "Switch to a regular map before joining a tournament.".into();
            self.changed();
            return;
        }
        let cup = &mut self.cup;
        cup.focus = None;
        match button {
            Button::Create => cup.send(Action::Create),
            Button::Watch(id) => cup.send(Action::Watch(id)),
            Button::Return => self.go(PAGE),
            Button::Ranks(open) => {
                cup.ranks.open = open;
                cup.ranks.naming = None;
                cup.first = 0;
            }
            Button::Name => cup.ranks.begin(),
            Button::Leave => cup.send(Action::Leave),
            Button::Seat(id, seat) => cup.send(Action::Seat(id, seat)),
            Button::Primary => {
                if let Some(action) = cup.room().and_then(|m| cup.primary(m)) {
                    cup.sending = matches!(action, Action::Choose { .. });
                    cup.send(action);
                }
            }
            Button::Map(i) if cup.room().is_some_and(|m| cup.my_turn(m)) => {
                cup.selected = Some(i);
            }
            Button::Scroll(next) => self.cup_scroll(if next { 1 } else { -1 }),
            _ => {
                let Some(d) = &mut cup.draft else { return };
                match button {
                    Button::Seconds(value)
                        if ROUND_SECONDS.contains(&value) && value != d.seconds =>
                    {
                        d.seconds = value
                    }
                    Button::Tier(mask) => {
                        let tiers = if d.tiers & mask == mask && mask != ALL {
                            d.tiers & !mask
                        } else {
                            d.tiers | mask
                        };
                        if tiers == 0 || tiers == d.tiers {
                            return;
                        }
                        d.tiers = tiers;
                        d.roll(&self.maps, &cup.missing, None);
                    }
                    Button::Map(i) => {
                        if !d.roll(&self.maps, &cup.missing, Some(i)) {
                            self.note =
                                "Every eligible map is in the pool. Add another tier to reroll."
                                    .into();
                            return;
                        }
                    }
                    _ => return,
                }
                cup.configure();
            }
        }
    }
    pub(super) fn cup_key(&mut self, key: &str, e: &Event) {
        if self.cup.ranks.naming.is_some() {
            if self.cup.ranks.typed(key, e) {
                self.changed();
            }
            return;
        }
        if e.kind != 2 {
            return;
        }
        match key {
            "escape" if self.cup.selected.is_some() => self.cup.selected = None,
            "escape" if self.cup_ranks().is_some() => self.cup_act(Button::Ranks(false)),
            "escape" => self.go(0),
            "pageup" | "pagedown" => self.cup_scroll(if key == "pageup" { -1 } else { 1 }),
            "tab" | "left" | "right" | "up" | "down" => {
                let buttons = self.cup_buttons();
                if buttons.is_empty() {
                    return;
                }
                let back = matches!(key, "left" | "up") || key == "tab" && e.ctrl & 2 != 0;
                let step = if matches!(key, "up" | "down")
                    && matches!(self.cup.focus, Some(Button::Map(_)))
                    && let Some(m) = self.cup.room()
                {
                    Panel::columns(self.cup.settings(m).2.len())
                } else {
                    1
                };
                let current = buttons.iter().position(|(b, _)| Some(*b) == self.cup.focus);
                let i = match current {
                    None if back => buttons.len() - 1,
                    None => 0,
                    Some(i) if back => (i + buttons.len() - step % buttons.len()) % buttons.len(),
                    Some(i) => (i + step) % buttons.len(),
                };
                self.cup.focus = Some(buttons[i].0);
            }
            "return" | "keypadenter" | "enter" | "space" if e.clicks == 0 => {
                let button = self.cup.focus.unwrap_or(Button::Primary);
                if self.cup_buttons().iter().any(|(b, _)| *b == button) {
                    self.act(Hit::Cup(button), 0);
                }
            }
            _ => return,
        }
        self.changed();
    }
}
