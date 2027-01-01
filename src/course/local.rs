// SPDX-License-Identifier: GPL-2.0-or-later
//! Desktop practice only. Unlike the pinned loader, accept WOS v1 documents
//! from the local library or download cache regardless of key order/spacing.
mod json;
#[cfg(test)]
mod tests;

use super::{
    Course,
    region::Region,
    zones::{Checkpoint, Start, Track},
};
use crate::{Result, V, bounded, check};
use json::Json;
use std::path::Path;

const MAX_BYTES: usize = 256 * 1024;

impl Course {
    /// Local movement rules only; never a substitute for `load` on a native route.
    pub fn load_local(maps: &Path, name: &str) -> Result<Self> {
        Self::local_identified(maps, name).map(|(course, _)| course)
    }

    /// Identify the exact bytes that were parsed, not a later read of the same path.
    pub fn local_identified(maps: &Path, name: &str) -> Result<(Self, [u8; 32])> {
        check(
            (1..=64).contains(&name.len())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
            "invalid local course name",
        )?;
        // A broken or edited local file must not silently switch layouts.
        let local = maps.join(format!("zones/local/{name}.json"));
        let (path, metadata) = match local.symlink_metadata() {
            Ok(metadata) => (local, metadata),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let dl = maps.join(format!("zones/dl/{name}.json"));
                let metadata = dl.symlink_metadata()?;
                (dl, metadata)
            }
            Err(e) => return Err(e.into()),
        };
        check(metadata.is_file(), "not a local zone file")?;
        let bytes = bounded(path, MAX_BYTES)?;
        Ok((decode(std::str::from_utf8(&bytes)?)?, crate::digest(&bytes)))
    }
}

impl Json {
    fn get(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Object(fields) => fields.get(name),
            _ => None,
        }
    }

    fn need(&self, name: &str) -> Result<&Self> {
        self.get(name)
            .ok_or_else(|| format!("missing zone field {name}").into())
    }

    fn array(&self, min: usize, max: usize) -> Result<&[Self]> {
        match self {
            Self::Array(items) if (min..=max).contains(&items.len()) => Ok(items),
            _ => Err("invalid zone array or count".into()),
        }
    }

    fn number(&self) -> Result<f32> {
        match self {
            Self::Number(value) if value.abs() <= 65536. => Ok(*value as f32),
            _ => Err("invalid zone number".into()),
        }
    }

    fn flag(&self, name: &str) -> Result<bool> {
        match self.get(name) {
            Some(Self::Bool(value)) => Ok(*value),
            None => Ok(true),
            _ => Err("invalid checkpoint flag".into()),
        }
    }
}

fn decode(text: &str) -> Result<Course> {
    let file = json::parse(text)?;
    check(
        matches!(file.need("formatVersion")?, Json::Number(1.)),
        "unsupported zone version",
    )?;
    let mut cap = file
        .get("maxVelocity")
        .map(Json::number)
        .transpose()?
        .unwrap_or(0.);
    if cap == 0. {
        cap = 3500.;
    }
    check((1. ..=32000.).contains(&cap), "invalid zone velocity cap")?;
    let routes = file.need("tracks")?;
    let mut tracks = vec![track(routes.need("main")?, false)?];
    if let Some(bonuses) = routes.get("bonuses") {
        for bonus in bonuses.array(0, 64)? {
            tracks.push(track(bonus, true)?);
        }
    }
    Ok(Course {
        tracks,
        cap,
        run: Default::default(),
    })
}

fn track(route: &Json, bonus: bool) -> Result<Track> {
    // A modifiers-only bonus occupies a number but has no playable leg.
    if bonus
        && route.get("zones").is_none()
        && matches!(route.get("defragModifiers"), Some(Json::Number(_)))
    {
        return Ok(Track {
            starts: vec![],
            checkpoints: vec![],
            ends: vec![],
        });
    }
    let zones = route.need("zones")?;
    let segments = zones
        .need("segments")?
        .array(1, if bonus { 1 } else { 128 })?;
    let mut starts = Vec::new();
    let mut checkpoints = Vec::new();
    for segment in segments {
        let required = segment.flag("checkpointsRequired")?;
        let ordered = segment.flag("checkpointsOrdered")?;
        let points = segment.need("checkpoints")?.array(1, 257)?;
        let (entrances, first) = regions(&points[0])?;
        starts.push(start(entrances, first)?);
        for point in &points[1..] {
            let (rings, _) = regions(point)?;
            // The practice clock has one ordered gate counter per linear
            // track. Don't turn optional, unordered or within-stage gates
            // into mandatory whole-course barriers. Filters, cancel and
            // global movement metadata are not simulated by this clock.
            if segments.len() == 1 && required && ordered {
                checkpoints.push(Checkpoint(rings));
            }
        }
    }
    let (ends, _) = regions(zones.need("end")?)?;
    Ok(Track {
        starts,
        checkpoints,
        ends,
    })
}

// Every region can arm the same start. Use the first authored destination
// for explicit restarts rather than mixing poses from alternate entrances.
fn start(regions: Vec<Region>, first: &Json) -> Result<Start> {
    let target = match first.get("teleDestTargetname") {
        Some(Json::String(name))
            if name.len() <= 128
                && !name.trim().is_empty()
                && !name.chars().any(char::is_control) =>
        {
            name.clone()
        }
        None => String::new(),
        _ => return Err("invalid local restart target".into()),
    };
    let position = match (first.get("teleDestPos"), first.get("teleDestYaw")) {
        (Some(pos), Some(yaw)) => {
            let p = pos.array(3, 3)?;
            let point: V = [p[0].number()?, p[1].number()?, p[2].number()?];
            Some((point, yaw.number()?))
        }
        (None, None) if !target.is_empty() => None,
        _ => return Err("missing or incomplete local restart destination".into()),
    };
    Ok(Start {
        regions,
        target,
        position,
    })
}

fn regions(zone: &Json) -> Result<(Vec<Region>, &Json)> {
    let items = zone.need("regions")?.array(1, 64)?;
    let regions = items.iter().map(region).collect::<Result<_>>()?;
    Ok((regions, &items[0]))
}

fn region(item: &Json) -> Result<Region> {
    let points = item.need("points")?.array(3, 64)?;
    let mut ring = Vec::with_capacity(points.len());
    for point in points {
        let xy = point.array(2, 2)?;
        ring.push([xy[0].number()?, xy[1].number()?]);
    }
    let area = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(&[x, y], &[u, v])| f64::from(x) * f64::from(v) - f64::from(y) * f64::from(u))
        .sum::<f64>();
    check(area != 0., "empty zone polygon")?;
    Region::new(
        ring,
        item.need("bottom")?.number()?,
        item.need("height")?.number()?,
    )
}
