// SPDX-License-Identifier: GPL-2.0-or-later
//! Headless entry point for the same Game, Surf and timer as the desktop.
//! These modules also define client-only methods. Nothing here initializes
//! graphics, devices, online services, the player's profile or a game loop.
#![allow(dead_code, unused_imports)]
#[path = "../rooms/src/arena/mod.rs"]
mod arena;
mod arena_server;
mod audio;
mod capture;
mod console;
#[cfg(feature = "goose")]
mod goose;
mod input;
#[path = "../tools/surflab/src/desktop.rs"]
mod labworker;
use labworker::{adviser, atlas, contact, cutoff, landmarks, search, sim};
mod loading;
mod maps;
mod material;
#[cfg(feature = "menu-web")]
mod menu_web;
mod mounts;
mod online;
mod pace;
mod pack;
mod paths;
mod photos;
mod play;
mod replay;
mod rider;
mod scene;
mod sender;
mod telemetry;
mod transition;
mod ui;
mod video;
mod zstd;
use pack::Result;
use wosnext::course;

fn main() -> pack::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [flag, mode, path] = args.as_slice()
        && flag == "--arena-worker"
    {
        return arena_server::run(mode, path.as_ref());
    }
    play::local_job::command(&args)
}
