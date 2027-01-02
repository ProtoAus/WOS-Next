// SPDX-License-Identifier: GPL-2.0-or-later
use super::{Client, Console, Duration, Game, Instant, PathBuf, Status};
use crate::console::browser::{Connection, Player, handle};
use surf_rooms::{Activity, arena};

pub(super) struct Directory {
    pub world: Activity,
    update_at: Instant,
    refresh_at: Instant,
    contacts: Vec<(String, bool, Option<String>)>,
}
impl Directory {
    pub fn new(dir: &str) -> Self {
        Self {
            world: Activity::default(),
            update_at: Instant::now(),
            refresh_at: Instant::now(),
            contacts: contacts(dir),
        }
    }
    pub fn enter(&mut self, name: &str, build: [u8; 32]) {
        self.world = Activity {
            map: name.to_ascii_lowercase(),
            build,
            paint: self.world.paint,
            gear: self.world.gear,
            epoch: self.world.epoch.saturating_add(1),
            route: None,
        };
        self.update_at = Instant::now();
        self.refresh_at = self.update_at;
    }
    pub fn publish(
        &mut self,
        game: &Game,
        console: &Console,
        client: &mut Client,
        now: Instant,
        hidden: bool,
    ) -> bool {
        if self.world.epoch == 0 || client.status() != Status::Online {
            return false;
        }
        if now >= self.update_at {
            self.world.paint = crate::rider::paint(console);
            self.world.gear = console.num("rider_gear") as u8;
            self.world.route = game
                .course
                .as_ref()
                .filter(|_| !hidden && arena::Mode::from_key(&self.world.map).is_none())
                .map(|course| {
                    let (track, stage) = course.attempt().leg();
                    (
                        track as u16,
                        if track == 0 && course.staged() {
                            stage as u16
                        } else {
                            0
                        },
                    )
                });
            if *client.activity() != self.world {
                client.publish(self.world.clone());
            }
            self.update_at = now + Duration::from_millis(250);
        }
        client.activity().epoch == self.world.epoch
    }
    pub fn refresh(&mut self, c: &mut Console, client: &Client, now: Instant) {
        let Some(browser) = c.browser.as_mut() else {
            return;
        };
        let status = match client.status() {
            Status::Joining => Connection::Connecting,
            Status::Online => Connection::Online,
            Status::Offline => Connection::Disconnected,
        };
        let current =
            arena::Mode::from_key(&self.world.map).filter(|_| self.world.build == arena::BUILD);
        if browser.arena_current != current {
            browser.arena_current = current;
            browser.changed();
        }
        // Chat and overhead tags use these portraits during play too.
        if status == browser.status && now < self.refresh_at {
            return;
        }
        let mut players = Vec::new();
        if status == Connection::Online {
            for member in client.members() {
                let a = member.activity();
                let profile = self
                    .contacts
                    .iter()
                    .find(|(name, _, _)| name == member.name());
                let synced = member
                    .roster_label()
                    .and_then(|s| browser.account.friend_for_seat(s));
                players.push(Player {
                    name: member.name().into(),
                    map: a.map.clone(),
                    route: a.route,
                    avatar: synced
                        .map(str::to_owned)
                        .or_else(|| profile.and_then(|p| p.2.clone())),
                    friend: synced.is_some()
                        || profile.is_some_and(|(_, manual, id)| {
                            *manual || id.as_deref().is_some_and(|h| browser.account.is_friend(h))
                        }),
                    build: a.build,
                });
            }
            if self.world.epoch != 0
                && let Some(name) = client.name()
            {
                players.push(Player {
                    name: name.into(),
                    map: self.world.map.clone(),
                    route: self.world.route,
                    avatar: browser
                        .room_avatar(name)
                        .cloned()
                        .or_else(|| self.contacts.iter().find(|p| p.0 == name)?.2.clone()),
                    friend: false,
                    build: self.world.build,
                })
            }
        }
        browser.presence(status, players);
        if status == Connection::Disconnected {
            browser.note = format!(
                "{}   /   F6  Reconnect",
                client.problem().unwrap_or("Lobby disconnected")
            );
        }
        self.refresh_at = now + Duration::from_millis(250);
    }
}

// Local invitation-scoped display preferences, not identity assertions. Never
// accept an image URL or an account binding from another rider. Only use the
// locally mapped full handle or a server-issued friend label. A five-digit seat
// suffix or display name alone isn't a unique account identifier.
fn contacts(dir: &str) -> Vec<(String, bool, Option<String>)> {
    let path = PathBuf::from(dir).join("contacts.tsv");
    if !path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 8192)
    {
        return vec![];
    }
    let Ok(data) = wosnext::bounded(&path, 8192) else {
        return vec![];
    };
    String::from_utf8_lossy(&data)
        .lines()
        .take(32)
        .filter_map(|line| {
            let mut words = line.split_ascii_whitespace();
            let name = words.next()?;
            let friend = match words.next()? {
                "friend" => true,
                "player" => false,
                _ => return None,
            };
            Some((name.into(), friend, words.next().and_then(handle)))
        })
        .collect()
}
