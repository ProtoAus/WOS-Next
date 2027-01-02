// SPDX-License-Identifier: GPL-2.0-or-later
//! Rankings of this server, and who this player is in them.
use super::{Arc, Client, Connection, Mail, Mutex, Result, mpsc, rustls};
use crate::{
    cup::ladder::{Hello, Standings, valid_alias},
    wire::{HELLO, RANKS, RANKS_VERSION, invite_file, read_cup, send_cup},
};
use std::path::Path;

type Identity = ([u8; 32], String);

/// The player's own secret and chosen name, shared by reconnects.
#[derive(Default, Clone)]
pub(super) struct Racer(Arc<Mutex<Option<Identity>>>);
impl Racer {
    pub fn set(&self, secret: [u8; 32], name: &str) {
        *self.0.lock().unwrap() = Some((secret, name.into()));
    }
    /// A server is its public key: the address and the certificate may change.
    pub fn hello(&self, certificate: &Path) -> Option<Hello> {
        let (secret, name) = self.0.lock().unwrap().clone()?;
        let cert = invite_file(certificate, 8192, false).ok()?.into();
        let server = rustls::server::ParsedCertificate::try_from(&cert).ok()?;
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &secret);
        let tag = ring::hmac::sign(&key, server.subject_public_key_info().as_ref());
        Some(Hello {
            key: tag.as_ref().try_into().ok(),
            name,
        })
    }
}

pub(super) struct Feed {
    standings: Arc<Standings>,
    /// Why the last name was refused.
    error: String,
    names: mpsc::Sender<String>,
}
impl Feed {
    pub fn standings(&self) -> &Standings {
        &self.standings
    }
    pub fn closed(&self) -> bool {
        self.names.is_closed()
    }
}

impl Client {
    /// Absent on a server without rankings.
    pub fn standings(&self) -> Option<&Arc<Standings>> {
        self.ranks.as_ref().map(|f| &f.standings)
    }
    pub fn name_refused(&self) -> Option<&str> {
        let error = self.ranks.as_ref()?.error.as_str();
        (!error.is_empty()).then_some(error)
    }
    /// A guest's name in the rankings. True means queued, not accepted.
    pub fn rename(&self, name: &str) -> bool {
        (name.is_empty() || valid_alias(name))
            && self
                .ranks
                .as_ref()
                .is_some_and(|f| f.names.try_send(name.into()).is_ok())
    }
}

pub(super) async fn stream(
    conn: &Connection,
    mail: &Mutex<Mail>,
    hello: Option<Hello>,
    arena: tokio::sync::oneshot::Receiver<()>,
) -> Result<()> {
    // A relay from before the rankings allows one extra stream. That one is
    // the arenas'.
    arena.await?;
    let (mut tx, mut rx) = conn.open_bi().await?;
    tx.write_all(RANKS_VERSION).await?;
    let mut hello = hello.unwrap_or(Hello {
        key: None,
        name: String::new(),
    });
    send_cup(&mut tx, &hello.encode(), HELLO).await?;
    let (names, mut queue) = mpsc::channel(2);
    let read = async {
        loop {
            let text = read_cup(&mut rx, RANKS).await?;
            let (error, body) = text.split_once('\n').ok_or("invalid standings")?;
            let standings = Standings::decode(body).ok_or("invalid standings")?;
            if error.len() > 80 || error.chars().any(char::is_control) {
                return Err("invalid standings".into());
            }
            mail.lock().unwrap().ranks = Some(Feed {
                standings: Arc::new(standings),
                error: error.into(),
                names: names.clone(),
            });
        }
    };
    let write = async {
        while let Some(name) = queue.recv().await {
            hello.name = name;
            send_cup(&mut tx, &hello.encode(), HELLO).await?;
        }
        Ok(())
    };
    tokio::select! { result = read => result, result = write => result }
}
