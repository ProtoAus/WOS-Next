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

use std::{num::NonZeroUsize, path::Path};
use wosnext::{
    Result,
    commands::{Map, Route},
};

#[derive(Debug, PartialEq)]
enum Selection {
    Route(Route),
    Bonus(NonZeroUsize),
}

fn selection(map: &Map, token: &str) -> Result<Selection> {
    if token == "main" {
        return Ok(Selection::Route(Route::MAIN));
    }
    if let Some(number) = token.strip_prefix('b') {
        let track = number.parse::<NonZeroUsize>()?;
        if number != track.to_string() {
            return Err("invalid bonus".into());
        }
        return Ok(Selection::Bonus(track));
    }
    let stage = token.parse()?;
    let route = if map.stages == 1 && stage == 1 {
        Route::MAIN
    } else {
        Route::stage(stage)?
    };
    map.has(route)?;
    Ok(Selection::Route(route))
}

pub(crate) fn run(maps: &Path, name: &str, token: &str) -> Result<()> {
    let map = Map::named(name).ok_or("unknown practice course")?;
    let selection = selection(map, token)?;
    let chart = atlas::Chart::prepare(maps, map, false)?;
    match selection {
        Selection::Route(Route::MAIN) if map.stages > 1 => chart.solve_itinerary(maps, map, None),
        Selection::Route(route) => chart.solve(maps, map, route, None, true),
        Selection::Bonus(track) => chart.solve_itinerary(maps, map, Some(track)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_distinguishes_main_stage_and_bonus() -> Result<()> {
        let garden = Map::named("surf_garden").unwrap();
        assert_eq!(selection(garden, "main")?, Selection::Route(Route::MAIN));
        assert_eq!(selection(garden, "1")?, Selection::Route(Route::stage(1)?));
        assert_eq!(
            selection(garden, "b2")?,
            Selection::Bonus(NonZeroUsize::new(2).unwrap())
        );
        let null = Map::named("surf_null").unwrap();
        assert_eq!(selection(null, "1")?, selection(null, "main")?);
        for bad in ["0", "11", "b", "b0", "b+1", "b01", "b1.5", "main2"] {
            assert!(selection(garden, bad).is_err(), "{bad}");
        }
        Ok(())
    }
}
