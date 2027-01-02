// SPDX-License-Identifier: GPL-2.0-or-later
//! A room reads a pose, never inputs. No game or console reference leaves
//! this thread. Classic invitations never gate play; directory admission is
//! checked independently by the desktop before committing a map transition.
pub mod auto;
mod directory;
mod linked;
mod portrait;
mod racer;
mod seat;
use crate::console::browser::{Join, greeting::UNNAMED};
use crate::{console::Console, play::Game, scene::V};
use directory::Directory;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use surf_rooms::{Client, Ghost, Pose, Scope, Status};

pub fn invitation(args: &[String], practice: bool) -> crate::pack::Result<Option<(&str, Scope)>> {
    let mut flags = args
        .iter()
        .enumerate()
        .filter_map(|(i, flag)| match flag.as_str() {
            "--room" | "--lobby" => Some((i, Scope::Local)),
            "--lan-room" | "--lan-lobby" => Some((i, Scope::Lan)),
            "--online" => Some((i, Scope::Internet)),
            _ => None,
        });
    let Some((i, scope)) = flags.next() else {
        return Ok(None);
    };
    let dir = args.get(i + 1).map_or("", String::as_str);
    crate::pack::check(
        (practice || args[i].ends_with("lobby") || scope == Scope::Internet)
            && flags.next().is_none()
            && !dir.is_empty()
            && !dir.starts_with('-')
            && !args
                .iter()
                .any(|a| matches!(a.as_str(), "--replay" | "--views" | "--shot")),
        "use one of --online, --lobby, --lan-lobby DIRECTORY or surf_anubis --practice with --room/--lan-room DIRECTORY",
    )?;
    Ok(Some((dir, scope)))
}

/// Explicit one-shot connection check. Never open a map or publish a pose.
pub fn check_invitation(dir: &str, flag: &str) -> crate::pack::Result<()> {
    let directory = flag != "--check-lan-room";
    let scope = if matches!(flag, "--check-online" | "--set-online") {
        Scope::Internet
    } else {
        Scope::Lan
    };
    let connect = if directory {
        Client::connect_directory
    } else {
        Client::connect_in
    };
    let mut client = connect(dir.as_ref(), env!("COURSE_ID"), scope)
        .map_err(|_| "Could not start room client")?;
    let start = Instant::now();
    loop {
        client.frame(Instant::now(), None);
        match client.status() {
            Status::Online => {
                client.shutdown();
                if flag == "--set-online" {
                    auto::remember(dir)?;
                    println!("Saved server for ordinary launches. Use --offline to skip it.");
                }
                let kind = if directory { "lobby" } else { "room" };
                println!(
                    "{scope:?} {kind} accepted this invitation. Disconnected without sending movement."
                );
                return Ok(());
            }
            Status::Offline => {
                return Err(client.problem().unwrap_or("Disconnected from room").into());
            }
            Status::Joining if start.elapsed() >= Duration::from_secs(7) => {
                return Err("Room check timed out".into());
            }
            Status::Joining => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

pub const COLOURS: [V; 8] = [
    [0.36, 0.86, 1.],
    [1., 0.72, 0.25],
    [0.38, 1., 0.62],
    [1., 0.53, 0.75],
    [0.78, 0.65, 1.],
    [1., 0.57, 0.36],
    [0.86, 1., 0.41],
    [0.38, 1., 0.91],
];

#[derive(Debug, PartialEq)]
pub enum Action {
    Say(String),
    Map(String),
    Tell(String, String),
    Mute(String, bool),
    Leave,
    Join,
    Invalid,
}

impl Action {
    pub fn message(text: String) -> Self {
        let Some(command) = text.trim_start().strip_prefix('/') else {
            return Self::Say(text);
        };
        if let Some(map) = command.strip_prefix("map ")
            && surf_rooms::valid_chat(map.trim())
        {
            return Self::Map(map.trim().into());
        }
        match Self::typed(command) {
            Some(a @ (Self::Map(_) | Self::Tell(_, _) | Self::Mute(..))) => a,
            _ => Self::Invalid, // Never broadcast a mistyped whisper.
        }
    }
    /// Called on typed console input only. Chat is one literal line, not
    /// console language. Never expand aliases or split at a semicolon.
    pub fn typed(line: &str) -> Option<Self> {
        let line = line.trim();
        let (word, tail) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let tail = tail.trim();
        Some(match word.to_ascii_lowercase().as_str() {
            "say" if surf_rooms::valid_chat(tail) => Self::Say(tail.to_owned()),
            "say_map" if surf_rooms::valid_chat(tail) => Self::Map(tail.into()),
            "tell" => {
                let (name, text) = tail.split_once(char::is_whitespace).unwrap_or_default();
                if !name.is_empty() && name.len() <= 16 && surf_rooms::valid_chat(text.trim()) {
                    Self::Tell(name.into(), text.trim().into())
                } else {
                    Self::Invalid
                }
            }
            "mute" | "unmute" if !tail.is_empty() => {
                Self::Mute(tail.to_owned(), word.eq_ignore_ascii_case("mute"))
            }
            "leave" if tail.is_empty() => Self::Leave,
            "join" if tail.is_empty() => Self::Join,
            "say" | "say_map" | "mute" | "unmute" | "leave" | "join" => Self::Invalid,
            _ => return None,
        })
    }
}

#[derive(Default)]
struct Backoff {
    failures: u32,
    due: Option<Instant>,
}

impl Backoff {
    fn failed(&mut self, now: Instant) {
        // Spread clients after an outage, cap retries at about twice per minute.
        let wait = 1u64 << self.failures.min(5);
        self.failures = self.failures.saturating_add(1);
        let jitter = u64::from(std::process::id()) * 71 % 500;
        self.due = Some(now + Duration::from_millis(wait * 1000 + jitter));
    }
}

pub struct Room {
    invitation: PathBuf,
    login: Option<linked::Login>,
    guest: surf_rooms::GuestSession,
    scope: Scope,
    client: Option<Client>,
    closing: Option<std::thread::JoinHandle<()>>,
    join_requested: bool,
    muted: Vec<String>,
    retry_at: Instant,
    backoff: Backoff,
    hidden: bool,
    epoch: u64,
    notice: Option<(Instant, &'static str)>,
    /// It was connected once.
    met: bool,
    directory: Option<Directory>,
    /// A tournament keeps a place for this player.
    place: seat::Place,
    /// Who this player is in the rankings, unless they have an account.
    racer: Option<racer::Racer>,
}
impl Room {
    pub fn automatic(dir: &str) -> Self {
        let mut room = Self::new(dir, Scope::Internet, true);
        let mut login = linked::Login::default();
        // Who had the place? A guest must come back as that same guest.
        if room.guest.secret().is_none() {
            login.start(room.invitation.clone());
        }
        room.login = Some(login);
        room.join_requested = true;
        room
    }
    pub fn open(dir: &str, scope: Scope, directory: bool) -> Self {
        let mut room = Self::new(dir, scope, directory);
        room.connect(Instant::now());
        room
    }
    fn new(dir: &str, scope: Scope, directory: bool) -> Self {
        let guest = seat::restore(dir).unwrap_or_default();
        let racer = directory.then(racer::Racer::load).flatten();
        if let Some(r) = &racer {
            guest.race_as(r.secret, &r.name);
        }
        Self {
            racer,
            login: None,
            directory: directory.then(|| Directory::new(dir)),
            invitation: dir.into(),
            guest,
            scope,
            client: None,
            closing: None,
            join_requested: false,
            muted: Vec::new(),
            retry_at: Instant::now(),
            backoff: Backoff::default(),
            hidden: false,
            epoch: 0,
            notice: None,
            met: false,
            place: Default::default(),
        }
    }
    fn leave(&mut self) {
        if let Some(mut old) = self.client.take() {
            old.swap_mutes(&mut self.muted);
            self.closing = Some(old.disconnect());
        }
        self.join_requested = false;
        self.backoff = Backoff::default();
        self.notice = None;
    }
    pub fn disconnect(mut self) -> Option<std::thread::JoinHandle<()>> {
        self.leave();
        self.closing
    }
    fn connect(&mut self, now: Instant) {
        self.closing = None;
        self.join_requested = false;
        self.retry_at = now + Duration::from_secs(1);
        self.backoff.due = None;
        self.client = if self.directory.is_some() {
            let seat = self
                .login
                .as_ref()
                .map_or(self.invitation.as_path(), |l| l.path(&self.invitation));
            Client::resume_directory(seat, env!("COURSE_ID"), self.scope, &self.guest)
        } else {
            Client::connect_in(&self.invitation, env!("COURSE_ID"), self.scope)
        }
        .ok();
        if let Some(new) = &mut self.client {
            new.swap_mutes(&mut self.muted);
        } else {
            self.notice = Some((now, "Cannot start room worker"));
        }
    }
    pub fn admit(
        &mut self,
        name: &str,
        build: [u8; 32],
        joining: Option<&Join>,
    ) -> crate::pack::Result<()> {
        let client = self.client.as_mut().ok_or("Lobby disconnected")?;
        client.frame(Instant::now(), None);
        crate::pack::check(
            client.status() == Status::Online,
            "Lobby disconnected during load",
        )?;
        if let Some(Join::Player(who, expected)) = joining {
            crate::pack::check(
                &build == expected,
                "This player is on a different map build",
            )?;
            crate::pack::check(
                client.members().iter().any(|p| {
                    p.name() == who
                        && p.activity().map.eq_ignore_ascii_case(name)
                        && p.activity().build == build
                }),
                "Player moved during load",
            )?;
        } else if joining.is_some() {
            crate::pack::check(
                client.members().iter().any(|p| {
                    p.activity().map.eq_ignore_ascii_case(name) && p.activity().build == build
                }),
                "Lobby emptied or uses a different BSP. Choose Maps to start your own.",
            )?;
        }
        Ok(())
    }
    pub fn connected(&self) -> bool {
        self.client
            .as_ref()
            .is_some_and(|c| c.status() == Status::Online)
    }
    /// Nobody answered so far, at least once.
    pub fn failed(&self) -> bool {
        !self.connected() && self.backoff.failures > 0
            || self
                .client
                .as_ref()
                .is_some_and(|c| c.status() == Status::Offline)
    }
    pub fn enter(&mut self, name: &str, build: [u8; 32]) {
        if let Some(directory) = &mut self.directory {
            directory.enter(name, build);
            self.epoch = self.epoch.wrapping_add(1)
        }
    }
    pub fn client(&self) -> Option<&Client> {
        self.client.as_ref()
    }
    /// Whether this player should be asked for a name. One they gave before,
    /// in the rankings, is theirs everywhere.
    pub fn unnamed(&mut self, c: &mut Console) -> bool {
        let Some(r) = &mut self.racer else {
            return false;
        };
        if let Some(name) = r.renamed(c.player()) {
            r.rename(&name);
            self.guest.race_as(r.secret, &name);
        } else if !r.name.is_empty() && c.player() == UNNAMED {
            c.rename(&r.name);
        }
        self.login.is_none() && c.player() == UNNAMED && !c.on("name_asked")
    }
    pub fn notice(&self) -> Option<&'static str> {
        self.notice.map(|(_, s)| s)
    }
    // Resolve against current membership, not a cached menu row. A short
    // name must be unambiguous; never retarget a message on a collision.
    fn recipient(&self, typed: String) -> String {
        let named = |c: &&Client| self.login.is_some() || c.standings().is_some();
        let Some(client) = self.client.as_ref().filter(named) else {
            return typed;
        };
        let roster = || {
            client
                .members()
                .iter()
                .map(|m| m.name())
                .chain(client.name())
        };
        for name in client.members().iter().map(|m| m.name()) {
            if name.eq_ignore_ascii_case(&typed)
                || crate::console::browser::display_alias(name, roster())
                    .eq_ignore_ascii_case(&typed)
            {
                return name.to_owned();
            }
        }
        typed
    }
    pub fn frame(&mut self, game: &Game, c: &mut Console, now: Instant) {
        if self
            .notice
            .is_some_and(|(at, _)| now.saturating_duration_since(at) > Duration::from_secs(4))
        {
            self.notice = None;
        }
        if self.backoff.due.is_some_and(|deadline| now >= deadline) {
            let backoff = std::mem::take(&mut self.backoff);
            let refused = self.client.as_ref().is_some_and(|c| !c.retryable());
            let notice = self.notice;
            self.leave();
            self.notice = notice;
            self.backoff.failures = backoff.failures;
            self.join_requested = true;
            // A linked ticket can have run out in the meantime. Get a new one.
            if refused
                && let Some(login) = &mut self.login
                && login.private()
                && !login.pending()
            {
                login.start(self.invitation.clone());
            }
        }
        while let Some(action) = c.room_actions.pop_front() {
            let warning = match action {
                Action::Leave => {
                    if let Some(login) = &mut self.login {
                        login.cancel();
                    }
                    self.leave();
                    continue;
                }
                Action::Join
                    if self
                        .client
                        .as_ref()
                        .is_none_or(|p| p.status() == Status::Offline) =>
                {
                    self.leave();
                    if let Some(login) = &mut self.login
                        && !login.pending()
                    {
                        login.start(self.invitation.clone());
                    }
                    self.join_requested = true;
                    "Rejoining room..."
                }
                Action::Join => "Already connected or joining",
                Action::Mute(name, mute) => {
                    let name = self.recipient(name);
                    if self.client.as_mut().is_some_and(|p| p.mute(&name, mute)) {
                        if mute { "Chat muted" } else { "Chat unmuted" }
                    } else {
                        "Player not in room"
                    }
                }
                Action::Say(text) => {
                    if self.client.as_ref().is_some_and(|p| p.say(&text)) {
                        continue;
                    }
                    "Message not sent"
                }
                Action::Map(text) => {
                    if self
                        .client
                        .as_ref()
                        .is_some_and(|p| self.on_current_map(p) && p.say_map(&text))
                    {
                        continue;
                    }
                    "Map message not sent"
                }
                Action::Tell(name, text) => {
                    let name = self.recipient(name);
                    if self.client.as_ref().is_some_and(|p| p.tell(&name, &text)) {
                        continue;
                    }
                    "Not sent: check player name or connection"
                }
                Action::Invalid => "Use /map TEXT, /tell NAME TEXT or /mute NAME",
            };
            self.notice = Some((now, warning));
        }
        self.identity(c);
        // A quick leave/join must neither block the game nor start two workers
        // using the same ticket. A second leave cancels even a pending join.
        if self.join_requested
            && !self.login.as_ref().is_some_and(linked::Login::pending)
            && now >= self.retry_at
            && self.closing.as_ref().is_none_or(|t| t.is_finished())
        {
            self.connect(now);
        }
        let Some(client) = self.client.as_mut() else {
            if self.directory.is_some()
                && let Some(b) = c.browser.as_mut()
            {
                let status = if self.join_requested {
                    crate::console::browser::Connection::Connecting
                } else {
                    crate::console::browser::Connection::Disconnected
                };
                b.arena_join = None;
                b.arena_available = [false; 2];
                b.presence(status, vec![])
            }
            c.room_draft = None;
            c.can_chat = false;
            return;
        };
        let mut hidden = c.combat.is_some()
            || game.watching()
            || game.noclip
            || game.camera.is_some()
            || client.cup().is_some_and(crate::tournament::spectator);
        if let Some(dir) = &mut self.directory {
            hidden |= !dir.publish(game, c, client, now, hidden)
        }
        if hidden != self.hidden {
            self.epoch = self.epoch.wrapping_add(1);
            self.hidden = hidden;
        }
        let p = &game.player;
        client.frame(
            now,
            (!hidden).then_some(Pose {
                tick: game.ticks,
                cut: game.strafe_epoch.wrapping_add(self.epoch),
                feet: p.pos,
                yaw: p.yaw % 360.,
                pitch: p.pitch,
                ducked: p.ducked != 0,
            }),
        );
        if let Some(dir) = &mut self.directory {
            if let Some(b) = c.browser.as_mut() {
                let available = surf_rooms::arena::Mode::BOTH.map(|m| client.arena_available(m));
                if b.arena_available != available {
                    b.arena_available = available;
                    b.changed();
                }
            }
            dir.refresh(c, client, now)
        }
        if self.directory.is_some() {
            if client.status() == Status::Online {
                if self.backoff.failures > 0 && self.met {
                    self.notice = Some((now, "Back in the lobby"));
                }
                self.met = true;
                self.backoff = Backoff::default();
                if let Some(r) = self.racer.as_mut().filter(|_| client.standings().is_some()) {
                    r.keep();
                    if let Some(b) = c.browser.as_mut() {
                        b.short_names = true;
                    }
                    let typed = c.browser.as_mut().and_then(|b| b.cup.ranks.rename.take());
                    let new = typed.or_else(|| r.renamed(c.player()));
                    if let Some(name) = new
                        && client.rename(&name)
                    {
                        let old = r.name.clone();
                        r.rename(&name);
                        self.guest.race_as(r.secret, &name);
                        // The same name beside their times, unless they gave
                        // those one of their own.
                        if c.player() == old || c.player() == UNNAMED {
                            let name = if name.is_empty() { UNNAMED } else { &name };
                            c.rename(name);
                        }
                    }
                }
                if let Some(cup) = client.cup() {
                    let guest = self.login.as_ref().is_none_or(|l| !l.private());
                    self.place
                        .update(cup, &self.invitation, guest.then_some(&self.guest), now);
                }
            } else if self.backoff.due.is_none()
                && (client.retryable()
                    || client.refused()
                    || self.place.worth_retrying(client.problem(), now))
            {
                if self.backoff.failures == 0 && self.met {
                    self.notice = Some((now, "Lobby connection lost. Surf on, reconnecting..."));
                }
                self.backoff.failed(now);
                if let Some(browser) = c.browser.as_mut() {
                    let why = match client.problem() {
                        Some(why) if client.refused() => why,
                        Some(why) if why.contains("full") => why,
                        _ if self.met => "Connection lost",
                        _ => "The lobby server does not answer",
                    };
                    browser.note = format!("{why}. Retrying automatically.  F6  Retry now");
                }
            }
        }
        c.can_chat = client.status() == Status::Online && !game.watching();
        if !c.can_chat {
            c.room_draft = None;
        }
    }
    fn identity(&mut self, console: &mut Console) {
        let Some(login) = &mut self.login else {
            return;
        };
        let mut switch = false;
        if let Some(b) = console.browser.as_mut() {
            // F5 can retry an unavailable account, but must never rejoin after
            // Leave. Do not disrupt a guest until a matching seat is available.
            if std::mem::take(&mut b.account.refresh_seat)
                && self
                    .client
                    .as_ref()
                    .is_some_and(|c| c.status() != Status::Offline)
                && !login.private()
                && !login.pending()
            {
                login.start(self.invitation.clone());
            }
        }
        let received = login.poll();
        if received && login.private() && self.client.is_some() {
            switch = true;
        }
        if let Some(b) = console.browser.as_mut() {
            b.short_names = true;
            if received && let Some((id, pixels)) = login.take_portrait() {
                b.link_portrait(id, pixels);
            }
            let raw = self
                .client
                .as_ref()
                .filter(|p| p.status() == Status::Online && login.private() && !switch)
                .and_then(Client::name);
            if raw != b.room_name.as_deref() {
                b.room_name = raw.map(str::to_owned);
                b.changed();
            }
            let status = match self.client.as_ref() {
                Some(client) if client.status() == Status::Offline => {
                    "Disconnected · F6 to reconnect"
                }
                Some(client) if client.status() == Status::Online && login.private() && !switch => {
                    b.display_name(client.name().unwrap_or("Connected"))
                }
                _ => login.note,
            };
            if b.account.multiplayer != status {
                status.clone_into(&mut b.account.multiplayer);
                b.changed();
            }
        }
        if switch {
            self.leave();
            self.join_requested = true;
        }
    }
    pub fn directory(&self) -> bool {
        self.directory.is_some()
    }
    pub fn retrying(&self) -> bool {
        self.backoff.due.is_some() || self.join_requested
    }
    /// Online or on the way there, as opposed to told to stay away.
    pub fn returning(&self) -> bool {
        self.retrying()
            || self
                .client
                .as_ref()
                .is_some_and(|c| c.status() != Status::Offline)
    }
    fn on_current_map(&self, client: &Client) -> bool {
        self.directory
            .as_ref()
            .is_none_or(|d| d.world.epoch != 0 && d.world.epoch == client.activity().epoch)
    }
    pub fn ghosts(&self, now: Instant, eye: V) -> impl Iterator<Item = (&str, V, Ghost)> {
        self.client
            .iter()
            .filter(|client| self.on_current_map(client))
            .flat_map(|c| c.peers())
            .filter_map(move |member| {
                let mut ghost = member.ghost(now)?;
                let feet = ghost.pose.feet;
                let d2 = (0..3).map(|i| (feet[i] - eye[i]).powi(2)).sum::<f32>();
                // At spawn everyone starts on the same point. Keep the near view clear.
                let d = d2.sqrt();
                ghost.alpha *= ((d - 80.) / 90.).clamp(0., 1.) * ((3200. - d) / 600.).clamp(0., 1.);
                if ghost.alpha <= 0. {
                    return None;
                }
                let colour = COLOURS[member.slot() % COLOURS.len()];
                if self.directory.is_none() {
                    // WSR1 remains compatible: its datagrams have no cosmetic fields.
                    let [r, g, b] = colour.map(|v| (v * 255.).round() as u32);
                    ghost.paint = [crate::rider::FINISHES[0].1, (r << 16) | (g << 8) | b];
                }
                Some((member.name(), colour, ghost))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tournament_ready_key_chat_and_pointer_share_one_action() {
        use crate::{console::browser::Browser, video::Event};
        use surf_rooms::cup::{Action as A, Match, Phase, Rider, Snapshot};
        let mut c = Console::new("surf_demo", true);
        c.can_chat = true;
        let mut b = Browser::new(false);
        let s = Snapshot {
            me: 1,
            room: Some(Match {
                id: 5,
                phase: Phase::Warmup,
                riders: vec![Rider {
                    id: 1,
                    seated: true,
                    loaded: true,
                    ..Default::default()
                }],
                ..Default::default()
            }),
            ..Default::default()
        };
        b.cup_update(Some(&s));
        c.browser = Some(Box::new(b));
        let e = |kind, key| Event::sample(1, kind, key);
        c.event(&e(2, "f4"));
        assert_eq!(
            c.browser.as_mut().unwrap().cup.pending.pop_front(),
            Some(s.command(A::Ready))
        );
        c.event(&e(2, "y"));
        c.event(&e(4, "!READY"));
        c.event(&e(2, "return"));
        assert!(c.room_actions.is_empty());
        assert_eq!(
            c.browser.as_mut().unwrap().cup.pending.pop_front(),
            Some(s.command(A::Ready))
        );
        c.cup_ready = Some([100., 100., 80., 60.]);
        c.event(&e(2, "y"));
        let mut click = e(6, "");
        click.key = 1;
        click.x = 110.;
        click.y = 123.;
        c.event(&click);
        assert!(!c.captured());
        assert_eq!(
            c.browser.as_mut().unwrap().cup.pending.pop_front(),
            Some(s.command(A::Ready))
        );
    }
    #[test]
    fn quick_chat_is_literal_private_and_cleared_on_change() {
        let mut c = Console::new("surf_anubis", true);
        let e = |kind, text| crate::video::Event::sample(1, kind, text);
        c.event(&e(2, "y"));
        assert!(!c.captured());
        c.can_chat = true;
        c.event(&e(2, "y"));
        assert!(c.captured());
        c.event(&e(4, "hi; quit"));
        c.event(&e(2, "return"));
        assert!(matches!(c.room_actions.pop_front(),Some(Action::Say(t)) if t=="hi; quit"));
        assert!(c.actions.is_empty() && !c.captured());
        c.event(&e(2, "y"));
        c.event(&e(4, "draft"));
        c.enter_level("surf_null", true);
        assert!(c.room_draft.is_none() && !c.can_chat);
        c.can_chat = true;
        c.binds.insert("y".into(), "+forward".into());
        c.event(&e(2, "y"));
        assert!(c.down("+forward") && !c.captured());
    }
    #[test]
    fn exactly_one_invitation_with_explicit_scope_in_practice() {
        let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(invitation(&[], true).unwrap(), None);
        for (flag, scope) in [("--room", Scope::Local), ("--lan-room", Scope::Lan)] {
            let a = args(&format!("{flag} player"));
            assert_eq!(invitation(&a, true).unwrap(), Some(("player", scope)));
            assert!(invitation(&a, false).is_err());
            assert!(invitation(&a[..1], true).is_err());
            for tail in [
                "--replay in.rec",
                "--shot",
                "--views v",
                "--room a",
                "--lan-room b",
            ] {
                assert!(invitation(&args(&format!("{flag} player {tail}")), true).is_err());
            }
        }
    }
    #[test]
    fn lobby_chat_never_broadcasts_malformed_whispers_or_runs_console_text() {
        use crate::video::Event;
        let mut c = Console::new("", true);
        c.invited = true;
        c.can_chat = true;
        c.picker.open = true;
        for (text, expected) in [
            ("hi; quit", Action::Say("hi; quit".into())),
            ("/map go; disconnect", Action::Map("go; disconnect".into())),
            ("/tell Mo hi!", Action::Tell("Mo".into(), "hi!".into())),
            (" /tell Mo", Action::Invalid),
            ("/tlel Mo x", Action::Invalid),
            ("/leave", Action::Invalid),
        ] {
            c.event(&Event::sample(1, 2, "f7"));
            assert!(c.room_draft.is_some());
            c.event(&Event::sample(2, 4, text));
            c.event(&Event::sample(3, 2, "return"));
            assert_eq!(c.room_actions.pop_front(), Some(expected));
            assert!(c.actions.is_empty() && c.room_draft.is_none());
        }
    }

    #[test]
    fn online_is_explicit_and_retry_delays_are_bounded() {
        let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(
            invitation(&args("--online mydir"), false).unwrap(),
            Some(("mydir", Scope::Internet))
        );
        for args in [
            "--online",
            "--online --lan-room",
            "--online dir --lobby dir",
            "--online player --replay x",
        ] {
            let words: Vec<_> = args.split_whitespace().map(String::from).collect();
            assert!(invitation(&words, false).is_err());
        }
        let mut retry = Backoff::default();
        let now = Instant::now();
        for wait in [1, 2, 4, 8, 16, 32, 32, 32] {
            retry.failed(now);
            assert_eq!((retry.due.unwrap() - now).as_secs(), wait);
        }
    }

    #[test]
    fn aliases_still_work_without_an_invitation() {
        let mut c = Console::new("surf_anubis", true);
        c.run("alias join cl_drawhud 0");
        c.visible = true;
        c.event(&crate::video::Event::sample(1, 4, "join"));
        c.event(&crate::video::Event::sample(2, 2, "return"));
        assert!(!c.on("cl_drawhud") && c.room_actions.is_empty());
    }
    #[test]
    fn leave_wins_even_when_the_hud_is_hidden_and_queue_full() {
        use crate::video::Event;
        let mut c = Console::new("surf_anubis", true);
        c.run("cl_drawhud 0");
        c.invited = true;
        c.visible = true;
        for _ in 0..8 {
            c.room_actions.push_back(Action::Say("queued".to_owned()));
        }
        c.event(&Event::sample(1, 4, "leave"));
        c.event(&Event::sample(2, 2, "return"));
        assert_eq!(c.room_actions.pop_front(), Some(Action::Leave));
        assert!(c.room_actions.is_empty());
    }
    #[test]
    #[ignore = "requires disposable relay and isolation from rooms/tools/reconnect.sh"]
    fn recover_directory_then_respect_leave() {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let root = std::env::var("SURF_RESTART_KEYS").unwrap();
        let start = || {
            Command::new(std::env::var_os("SURF_RESTART_RELAY").unwrap())
                .args([
                    "--directory",
                    &format!("{root}/relay"),
                    "127.0.0.1:44033",
                    env!("COURSE_ID"),
                ])
                .stdin(Stdio::piped())
                .spawn()
                .unwrap()
        };
        let stop = |mut host: std::process::Child| {
            host.stdin.as_mut().unwrap().write_all(b"quit\n").unwrap();
            assert!(host.wait().unwrap().success());
        };
        let game = Game::new("", Some(([0.; 3], [0.; 3]))).unwrap();
        let mut c = Console::new("", true);
        let host = start();
        let mut room = Room::open(&format!("{root}/players/Blue"), Scope::Local, true);
        let mut until = |room: &mut Room, ready: fn(&Room) -> bool| {
            let until = Instant::now() + Duration::from_secs(12);
            loop {
                room.frame(&game, &mut c, Instant::now());
                if ready(room) {
                    break;
                }
                assert!(
                    Instant::now() < until,
                    "{:?}",
                    room.client().map(|p| (p.status(), p.problem()))
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        until(&mut room, Room::connected);
        room.enter("surf_test", [1; 32]);
        until(&mut room, |r| r.client().unwrap().activity().epoch > 0);
        stop(host);
        until(&mut room, Room::retrying);
        let host = start();
        until(&mut room, |r| {
            r.connected() && r.client().unwrap().activity().map == "surf_test"
        });
        stop(host);
        until(&mut room, Room::retrying);
        c.room_actions.push_back(Action::Leave);
        room.frame(&game, &mut c, Instant::now());
        room.frame(&game, &mut c, Instant::now() + Duration::from_secs(60));
        assert!(!room.retrying() && room.client().is_none() && !c.can_chat);
    }
    #[test]
    fn chat_is_not_a_console_program() {
        let mut c = Console::new("surf_anubis", true);
        c.invited = true;
        let initial = c.lines.len();
        c.visible = true;
        c.event(&crate::video::Event::sample(
            1,
            4,
            "say Hello; quit; map surf_garden",
        ));
        c.event(&crate::video::Event::sample(2, 2, "return"));
        c.event(&crate::video::Event::sample(3, 2, "up"));
        assert!(c.input.is_empty() && c.actions.is_empty());
        assert_eq!(c.lines.len(), initial);
        assert_eq!(
            c.room_actions.pop_front(),
            Some(Action::Say("Hello; quit; map surf_garden".into()))
        );
        c.run("say not_from_a_config_file");
        assert!(c.room_actions.is_empty());
    }
}
