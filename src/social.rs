// SPDX-License-Identifier: GPL-2.0-or-later
//! A room reads a pose, never inputs. No game or console reference leaves
//! this thread. Classic invitations never gate play; directory admission is
//! checked independently by the desktop before committing a map transition.
mod directory;
use crate::console::browser::Join;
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
            _ => None,
        });
    let Some((i, scope)) = flags.next() else {
        return Ok(None);
    };
    let dir = args.get(i + 1).map_or("", String::as_str);
    crate::pack::check(
        (practice || args[i].ends_with("lobby"))
            && flags.next().is_none()
            && !dir.is_empty()
            && !dir.starts_with('-')
            && !args
                .iter()
                .any(|a| matches!(a.as_str(), "--replay" | "--views" | "--shot")),
        "use a single --lobby/--lan-lobby DIRECTORY or surf_anubis --practice with --room/--lan-room DIRECTORY",
    )?;
    Ok(Some((dir, scope)))
}

/// Explicit one-shot connection check. Never open a map or publish a pose.
pub fn check_lan(dir: &str, directory: bool) -> crate::pack::Result<()> {
    let connect = if directory {
        Client::connect_directory
    } else {
        Client::connect_in
    };
    let mut client = connect(dir.as_ref(), env!("COURSE_ID"), Scope::Lan)
        .map_err(|_| "Could not start room client")?;
    let start = Instant::now();
    loop {
        client.frame(Instant::now(), None);
        match client.status() {
            Status::Online => {
                client.shutdown();
                let kind = if directory { "lobby" } else { "room" };
                println!(
                    "LAN {kind} accepted this invitation. Disconnected without sending movement."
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
    Mute(String, bool),
    Leave,
    Join,
    Invalid,
}

impl Action {
    /// Called on typed console input only. Chat is one literal line, not
    /// console language. Never expand aliases or split at a semicolon.
    pub fn typed(line: &str) -> Option<Self> {
        let line = line.trim();
        let (word, tail) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let tail = tail.trim();
        Some(match word.to_ascii_lowercase().as_str() {
            "say" if surf_rooms::valid_chat(tail) => Self::Say(tail.to_owned()),
            "mute" | "unmute" if !tail.is_empty() => {
                Self::Mute(tail.to_owned(), word.eq_ignore_ascii_case("mute"))
            }
            "leave" if tail.is_empty() => Self::Leave,
            "join" if tail.is_empty() => Self::Join,
            "say" | "mute" | "unmute" | "leave" | "join" => Self::Invalid,
            _ => return None,
        })
    }
}

pub struct Room {
    invitation: PathBuf,
    scope: Scope,
    client: Option<Client>,
    closing: Option<std::thread::JoinHandle<()>>,
    join_requested: bool,
    muted: Vec<String>,
    retry_at: Instant,
    hidden: bool,
    epoch: u64,
    notice: Option<(Instant, &'static str)>,
    directory: Option<Directory>,
}
impl Room {
    pub fn open(dir: &str, scope: Scope, directory: bool) -> Self {
        let mut room = Self {
            directory: directory.then(|| Directory::new(dir)),
            invitation: dir.into(),
            scope,
            client: None,
            closing: None,
            join_requested: false,
            muted: Vec::new(),
            retry_at: Instant::now(),
            hidden: false,
            epoch: 0,
            notice: None,
        };
        room.connect(Instant::now());
        room
    }
    fn leave(&mut self) {
        if let Some(mut old) = self.client.take() {
            old.swap_mutes(&mut self.muted);
            self.closing = Some(old.disconnect());
        }
        self.join_requested = false;
        self.notice = None;
    }
    pub fn disconnect(mut self) -> Option<std::thread::JoinHandle<()>> {
        self.leave();
        self.closing
    }
    fn connect(&mut self, now: Instant) {
        self.closing = None;
        self.join_requested = false;
        self.notice = None;
        self.retry_at = now + Duration::from_secs(1);
        let connect = if self.directory.is_some() {
            Client::connect_directory
        } else {
            Client::connect_in
        };
        self.client = connect(&self.invitation, env!("COURSE_ID"), self.scope).ok();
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
    pub fn enter(&mut self, name: &str, build: [u8; 32]) {
        if let Some(directory) = &mut self.directory {
            directory.enter(name, build);
            self.epoch = self.epoch.wrapping_add(1)
        }
    }
    pub fn client(&self) -> Option<&Client> {
        self.client.as_ref()
    }
    pub fn notice(&self) -> Option<&'static str> {
        self.notice.map(|(_, s)| s)
    }
    pub fn frame(&mut self, game: &Game, c: &mut Console, now: Instant) {
        if self
            .notice
            .is_some_and(|(at, _)| now.saturating_duration_since(at) > Duration::from_secs(4))
        {
            self.notice = None;
        }
        while let Some(action) = c.room_actions.pop_front() {
            let warning = match action {
                Action::Leave => {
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
                    self.join_requested = true;
                    "Rejoining room..."
                }
                Action::Join => "Already connected or joining",
                Action::Mute(name, mute) => {
                    if self.client.as_mut().is_some_and(|p| p.mute(&name, mute)) {
                        if mute { "Chat muted" } else { "Chat unmuted" }
                    } else {
                        "Player not in room"
                    }
                }
                Action::Say(text) => {
                    if self
                        .client
                        .as_ref()
                        .is_some_and(|p| self.on_current_map(p) && p.say(&text))
                    {
                        continue;
                    }
                    "Message not sent"
                }
                Action::Invalid => "Use say <message>, mute/unmute <name>, leave or join",
            };
            self.notice = Some((now, warning));
        }
        // A quick leave/join must neither block the game nor start two workers
        // using the same ticket. A second leave cancels even a pending join.
        if self.join_requested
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
                b.presence(status, vec![])
            }
            c.room_draft = None;
            c.can_chat = false;
            return;
        };
        let mut hidden = game.watching() || game.noclip || game.camera.is_some();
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
            dir.refresh(c, client, now)
        }
        c.can_chat = client.status() == Status::Online
            && !game.watching()
            && self
                .directory
                .as_ref()
                .is_none_or(|d| d.world.epoch != 0 && d.world.epoch == client.activity().epoch);
        if !c.can_chat {
            c.room_draft = None;
        }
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
