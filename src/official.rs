// SPDX-License-Identifier: GPL-2.0-or-later
//! Clean times on the official World of Surf boards, for players who linked
//! Steam. The window is src/console/browser/link.rs, the work is done by
//! src/official/worker.rs. Before a player asks for a link nothing is made,
//! asked or sent; `run_send 0` stops the sending.
use crate::{console::Console, play::saves::Saves};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
};
mod net;
mod worker;

/// What the player or the game wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Link,
    /// The four digits from the page.
    Number(String),
    Stop,
    /// A run was saved.
    Kept,
    /// run_send
    Sending(bool),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// Official times are not for this session: offline, a capture, a test.
    #[default]
    None,
    Off,
    Checking,
    Opening,
    /// The address the browser shows.
    Waiting(String),
    Number {
        name: String,
        /// The account this installation was linked to before.
        was: String,
    },
    Linked(String),
    Banned(String),
    Problem(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Told {
    State(State),
    /// The player's public mark on World of Surf.
    Mark(String),
    Waiting(usize),
    News(String, bool),
    Log(String),
    Filed,
    /// A clean time that could be official, and no account.
    Hint,
}

/// Lives on when the map changes.
#[derive(Default)]
pub struct Official {
    work: Option<(Sender<Ask>, Receiver<Told>)>,
    hinted: bool,
    sending: Option<bool>,
}

impl Official {
    pub fn open(playing: bool, runs: PathBuf) -> Self {
        if !playing {
            return Self::default();
        }
        let (asked, todo) = channel();
        let (told, answers) = channel();
        let places = worker::Places {
            key: Path::new("cfg").join("account.key"),
            sent: Path::new("cfg").join("account.sent"),
            runs,
        };
        let started = std::thread::Builder::new()
            .name("wos-official".into())
            .spawn(move || worker::Worker::new(places, told, Box::new(net::send)).run(&todo));
        Self {
            work: started.is_ok().then_some((asked, answers)),
            ..Self::default()
        }
    }

    /// Once a frame. `kept`: a run is on the disk since the last one.
    pub fn frame(&mut self, kept: bool, s: &mut Saves, c: &mut Console) {
        let Some((asked, answers)) = &self.work else {
            return;
        };
        for ask in c.link_asks() {
            let _ = asked.send(ask);
        }
        let on = c.on("run_send");
        if self.sending.replace(on) != Some(on) {
            let _ = asked.send(Ask::Sending(on));
        }
        if kept {
            let _ = asked.send(Ask::Kept);
        }
        while let Ok(told) = answers.try_recv() {
            match told {
                Told::State(state) => {
                    if let State::Waiting(page) = &state
                        && !crate::video::browse(page)
                    {
                        c.log("Could not open a browser. The address can be copied.");
                    }
                    c.link_state(state);
                }
                Told::Mark(mark) => c.link_mark(&mark),
                Told::Waiting(n) => c.link_waiting(n),
                Told::News(text, bad) => {
                    c.log(&text);
                    s.news(&text, bad);
                }
                Told::Log(text) => c.log(&text),
                Told::Filed => c.placement_changed(),
                Told::Hint if self.hinted => (),
                Told::Hint => {
                    self.hinted = true;
                    let text = "Clean time! Link Steam on the Account page to put it on the official boards.";
                    c.log(text);
                    s.news(text, false);
                }
            }
        }
    }
}
