// SPDX-License-Identifier: GPL-2.0-or-later
//! Offline only. No guide store, recordings, public TAS or persistent game state.
//! The model never sees the source family or map identifier. They live in the
//! envelope solely to prevent overlap between train and held-out evaluations.
use super::{open, search, select};
use std::{collections::BTreeSet, fs::OpenOptions, io::Write, path::Path, time::Instant};
use wosnext::{
    Result, bounded, check, digest,
    labfeed::Phase,
    labmemory::{Mode, Session, Stop},
    labrank::Model,
};

const MAGIC: &[u8; 8] = b"SLSTUDY1";
const MAX_CASES: usize = 128;
#[derive(Clone, Copy)]
pub(super) enum Policy<'a> {
    Base,
    Learned(&'a Model),
    Control,
}

struct Study {
    families: BTreeSet<String>,
    maps: BTreeSet<[u8; 32]>,
    model: Model,
}
impl Study {
    fn encode(&self) -> Vec<u8> {
        let mut b = MAGIC.to_vec();
        for set in [
            &self
                .families
                .iter()
                .map(|s| digest(s.as_bytes()))
                .collect::<BTreeSet<_>>(),
            &self.maps,
        ] {
            b.extend((set.len() as u32).to_le_bytes());
            for k in set {
                b.extend(k);
            }
        }
        b.extend(self.model.encode());
        b.extend(digest(&b));
        b
    }
}
fn decode(b: &[u8]) -> Result<(BTreeSet<[u8; 32]>, BTreeSet<[u8; 32]>, Model)> {
    check(b.starts_with(MAGIC) && b.len() >= 48, "invalid study file")?;
    let (raw, tail) = b.split_at(b.len() - 32);
    check(digest(raw) == tail, "study checksum mismatch")?;
    let mut rest = &raw[8..];
    let mut read_set = || -> Result<BTreeSet<[u8; 32]>> {
        check(rest.len() >= 4, "short study")?;
        let count = u32::from_le_bytes(rest[..4].try_into()?) as usize;
        check(
            (1..=MAX_CASES).contains(&count) && rest.len() >= 4 + count * 32,
            "bad study case count",
        )?;
        let set: BTreeSet<_> = rest[4..4 + count * 32]
            .as_chunks::<32>()
            .0
            .iter()
            .copied()
            .collect();
        check(set.len() == count, "duplicate training group")?;
        rest = &rest[4 + count * 32..];
        Ok(set)
    };
    Ok((read_set()?, read_set()?, Model::decode(rest)?))
}

/// Explicit family tags group variants and recompiled editions together. Also
/// deny exact BSP reuse or an identical name even if a caller changes a tag.
fn case(token: &str) -> Result<(&str, &str, &str)> {
    let (pair, route) = token
        .rsplit_once(':')
        .ok_or("expected [family/]map:route")?;
    let (family, name) = pair.split_once('/').unwrap_or((pair, pair));
    for text in [family, name] {
        check(
            !text.is_empty()
                && text.len() <= 128
                && text.bytes().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-'
                }),
            "bad study family/map",
        )?;
    }
    Ok((family, name, route))
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    if let [_, verb, token, values @ ..] = args
        && matches!(verb.as_str(), "scan" | "cost")
    {
        let (_, name, route) = case(token)?;
        let mut game = super::mount(name)?;
        let leg = select(&game, route)?.leg();
        let v: Vec<f32> = values
            .iter()
            .map(|v| v.parse())
            .collect::<std::result::Result<_, _>>()?;
        if verb == "cost" {
            let chart = super::chart(name, &game)?;
            return search::cost(&mut game, chart, leg, &v);
        }
        let course = game.course.as_ref().ok_or("no timer")?;
        search::scan(&super::chart(name, &game)?, course, leg.0, &v);
        return Ok(());
    }
    if let [_, verb, token] = args
        && verb == "scout"
    {
        let (_, name, route) = case(token)?;
        let mut game = super::mount(name)?;
        let target = select(&game, route)?;
        let map = super::deep_map(name, &game)?;
        let mut memory = Session {
            mode: Mode::Fresh,
            ..Default::default()
        };
        return search::solve(&mut game, target, &mut memory, Some(map), |b| {
            if b.final_line() {
                let end = b.lead.last().map(|d| d.pos);
                println!("{token}: {:?} {} ticks, {end:?}", b.phase, b.lead.len());
            }
            Ok(())
        });
    }
    if let [_, verb, cases @ ..] = args
        && verb == "route"
    {
        for token in cases {
            let (_, name, route) = case(token)?;
            let mut game = super::mount(name)?;
            let leg = select(&game, route)?.leg();
            println!("{token}");
            let chart = super::chart(name, &game)?;
            search::describe(&mut game, chart, leg)?;
        }
        return Ok(());
    }
    let [_, verb, file, cases @ ..] = args else {
        return Err(
            "--surf-study train|test|revisit /absolute/model [family/]map:route ...".into(),
        );
    };
    check(
        (1..=MAX_CASES / 2).contains(&cases.len()) && Path::new(file).is_absolute(),
        "use an absolute model path with 1..64 examples",
    )?;
    let train = verb == "train";
    let revisit = verb == "revisit";
    check(
        train || revisit || verb == "test",
        "expected train, test or revisit",
    )?;
    let source = if train {
        None
    } else {
        Some(decode(&bounded(file, 16384)?)?)
    };
    let mut families = BTreeSet::new();
    let mut maps = BTreeSet::new();
    let mut examples = vec![];
    let mut counts = [0; 3];
    let mut paired = [0; 2];
    let mut cost = [0u128; 3];
    let mut unique = BTreeSet::new();
    for (index, token) in cases.iter().enumerate() {
        let (family, name, route) = case(token)?;
        let mut game = open(name)?;
        let target = select(&game, route)?;
        let files = game.guide_files.ok_or("missing local map")?;
        check(
            files.zone.is_some() && unique.insert((files.bsp, route)),
            "untimed or duplicate study case",
        )?;
        if let Some((seen, bsp, model)) = &source {
            check(
                ![family, name]
                    .iter()
                    .any(|tag| seen.contains(&digest(tag.as_bytes())))
                    && !bsp.contains(&files.bsp),
                "training family leaked into held-out cases",
            )?;
            // Held-out cold tests must never consume route memory. Revisit
            // explicitly builds one temporary, model-free bank per case.
            let mut seed = Session::default();
            if revisit {
                seed.mode = Mode::Fresh;
                let clock = Instant::now();
                let (b, _, _, stop) =
                    search::experiment(&mut game, target, Policy::Base, None, &mut seed)?;
                check(
                    stop != Stop::Timeout && !seed.output.is_empty(),
                    "inconclusive revisit seed",
                )?;
                println!(
                    "case={token} seed={:?} steps={} ms={} approaches={}",
                    b.phase,
                    b.steps,
                    clock.elapsed().as_millis(),
                    seed.output.len()
                );
            }
            drop(game);
            // Counterbalance order and start each arm with a clean mover.
            let arms = [
                ("base", Policy::Base),
                ("rank", Policy::Learned(model)),
                ("control", Policy::Control),
            ];
            let mut won = [false; 3];
            for j in 0..arms.len() {
                let arm = (index + j) % arms.len();
                let (label, policy) = arms[arm];
                let mut world = open(name)?;
                check(
                    world
                        .guide_files
                        .is_some_and(|f| f.token() == files.token()),
                    "study files changed",
                )?;
                let clock = Instant::now();
                let mut memory = if revisit {
                    Session {
                        mode: Mode::Resume,
                        saved: seed.output.clone(),
                        generation: 1,
                        ..Session::default()
                    }
                } else {
                    Session::default()
                };
                let (b, stage, gates, stop) =
                    search::experiment(&mut world, target, policy, None, &mut memory)?;
                check(
                    stop != wosnext::labmemory::Stop::Timeout,
                    "wall timeout: comparison invalid",
                )?;
                won[arm] = b.phase == Phase::Verified;
                counts[arm] += usize::from(won[arm]);
                cost[arm] += clock.elapsed().as_millis();
                println!(
                    "case={token} arm={label} phase={:?} ticks={} stage={stage} gates={gates} steps={} stop={stop:?} resumed={} ms={}",
                    b.phase,
                    b.lead.len() - 1 - b.zero,
                    b.steps,
                    memory.resumed,
                    clock.elapsed().as_millis()
                );
            }
            paired[0] += usize::from(won[1] && !won[0]);
            paired[1] += usize::from(!won[1] && won[0]);
        } else {
            families.extend([name.to_string(), family.to_string()]);
            maps.insert(files.bsp);
            let mut pairs = vec![];
            let (b, _, _, stop) = search::experiment(
                &mut game,
                target,
                Policy::Base,
                Some(&mut pairs),
                &mut Session::default(),
            )?;
            check(
                stop != wosnext::labmemory::Stop::Timeout,
                "training wall timeout",
            )?;
            println!(
                "train={token} phase={:?} steps={} pairs={}",
                b.phase,
                b.steps,
                pairs.len()
            );
            examples.extend(pairs);
        }
    }
    if train {
        let model = Model::fit(&examples)?;
        let data = Study {
            families,
            maps,
            model,
        }
        .encode();
        let mut stream = OpenOptions::new().write(true).create_new(true).open(file)?;
        stream.write_all(&data)?;
        stream.sync_all()?;
        println!(
            "fit pairs={} cases={} model_bytes={} (experimental; not activated)",
            examples.len(),
            cases.len(),
            data.len()
        );
    } else {
        println!(
            "{verb} held-out cases={} verified baseline={} learned={} control={} wins={} losses={} ms={cost:?} (not activated)",
            cases.len(),
            counts[0],
            counts[1],
            counts[2],
            paired[0],
            paired[1]
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouped_holdout_and_checked_envelope() -> Result<()> {
        use wosnext::labrank::DIM;
        assert_eq!(
            case("garden/surf_garden_v2:7")?,
            ("garden", "surf_garden_v2", "7")
        );
        assert!(case("bad/../files:main").is_err());
        let s = Study {
            families: ["garden".to_string()].into(),
            maps: [[3; 32]].into(),
            model: Model::fit(&[([1.; DIM], [0.; DIM])])?,
        };
        let mut b = s.encode();
        let (seen, maps, _) = decode(&b)?;
        assert!(seen.contains(&digest(b"garden")) && maps.contains(&[3; 32]));
        b[39] ^= 1;
        assert!(decode(&b).is_err());
        Ok(())
    }
}
