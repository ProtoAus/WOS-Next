// SPDX-License-Identifier: GPL-2.0-or-later
//! The desktop binary is also its own isolated guide worker. It starts here
//! before any window, profile, room or game world is opened. The CLI additionally
//! uses the recording and analysis routines in these modules.
#![allow(dead_code)]
pub(crate) mod adviser;
pub(crate) mod atlas;
pub(crate) mod contact;
pub(crate) mod cutoff;
pub(crate) mod landmarks;
pub(crate) mod search;
pub(crate) mod sim;

use std::path::Path;
use wosnext::{
    Result,
    commands::{Map, Route},
};

pub(crate) fn run(maps: &Path, name: &str, stage: &str) -> Result<()> {
    let map = Map::named(name).ok_or("unknown practice course")?;
    let stage = stage.parse()?;
    let route = if map.stages == 1 && stage == 1 {
        Route::MAIN
    } else {
        Route::stage(stage)?
    };
    map.has(route)?;
    let chart = atlas::Chart::prepare(maps, map, false)?;
    chart.solve(maps, map, route, None, true)
}
