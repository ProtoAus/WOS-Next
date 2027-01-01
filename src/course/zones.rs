// SPDX-License-Identifier: GPL-2.0-or-later
//! Decoder for pinned local v1 documents, not a general JSON reader.
use super::region::Region;
use crate::{Result, V, bounded, check, hash};
use std::path::Path;

pub(super) struct Start {
    pub regions: Vec<Region>,
    pub target: String,
    pub position: Option<(V, f32)>,
}

impl Start {
    pub(super) fn contains(&self, p: V) -> bool {
        self.regions.iter().any(|r| r.contains(p))
    }

    pub(super) fn touches(&self, a: V, b: V) -> bool {
        self.regions.iter().any(|r| r.touches(a, b))
    }
}

// A gate can be reached by either of two separate routes (Anubis bonus 3).
pub(super) struct Checkpoint(pub(super) Vec<Region>);

impl Checkpoint {
    pub(super) fn touches(&self, a: V, b: V) -> bool {
        self.0.iter().any(|r| r.touches(a, b))
    }

    pub(super) fn contact(&self, a: V, b: V) -> f32 {
        self.0
            .iter()
            .filter(|r| r.touches(a, b))
            .map(|r| r.contact(a, b))
            .fold(1., f32::min)
    }
}

pub(super) struct Track {
    pub starts: Vec<Start>,
    pub checkpoints: Vec<Checkpoint>,
    pub ends: Vec<Region>,
}

pub(super) fn load(maps: &Path, name: &str) -> Result<(f32, Vec<Track>)> {
    // Null and Garden omit maxVelocity. Pin the former's map_surf_null.cfg
    // override and the latter's default surf cap; never execute map configs.
    let (digest, cap, stages, gates, bonus_gates): (_, _, _, _, &[usize]) = match name {
        "surf_null" => (
            "5934658885f1441e09afbea3435d3bf70cf8867e377263bee3c49fc0efffbb4f",
            10000.,
            1,
            0,
            &[],
        ),
        "surf_garden" => (
            "488f2963019ec1e20ce49bcc73073c57c2e5dc5caceab0e5efaf1bb4900ae808",
            3500.,
            10,
            0,
            &[0; 3],
        ),
        "surf_anubis" => (
            "d7a705ff768cee1ea3fd6bf7149849675cf33c71274c355a7fa074590796fa47",
            3500.,
            3,
            0,
            &[0, 1, 1, 0, 0, 0, 0, 1, 0],
        ),
        "surf_boreas" => (
            "fee914dd93908720a56c7db7676496382568633f10be6273cc8a943546f79748",
            5000.,
            1,
            2,
            &[],
        ),
        "surf_demise" => (
            "1ea6d7390e724314a4e0f17ae9233464f6d686c883b1df0cb469a063bf548769",
            5000.,
            1,
            3,
            &[0],
        ),
        "surf_tensor2" => (
            "d3b60ede6e25c728fc4f300b4660b999d2d249a0b4ee34f4c1e129ac8d2fe232",
            3500.,
            8,
            0,
            &[0; 6],
        ),
        _ => return Err("no pinned practice course for this map".into()),
    };
    let path = maps.join(format!("zones/local/{name}.json"));
    let mut bytes = bounded(&path, 16 * 1024).map_err(|e| format!("{}: {e}", path.display()))?;
    check(
        hash(&bytes) == digest,
        &format!("{name}: local zone file changed"),
    )?;
    // Null is pretty-printed. Preserve spaces inside strings (e.g. stage names).
    check(!bytes.contains(&b'\\'), "unsupported zone escape")?;
    let mut quoted = false;
    bytes.retain(|&c| {
        if c == b'"' {
            quoted = !quoted;
        }
        quoted || !matches!(c, b' ' | b'\t' | b'\r' | b'\n')
    });
    let mut file = File(std::str::from_utf8(&bytes)?);
    file.expect("{")?;
    let version_first = file.take(r#""formatVersion":1,"#);
    file.expect(r#""dataTimestamp":"#)?;
    file.scalar()?.parse::<u64>()?;
    if !version_first {
        file.expect(r#","formatVersion":1"#)?;
    }
    if file.take(r#","maxVelocity":"#) {
        check(file.number()? == cap, "unexpected course velocity cap")?;
    }
    file.expect(r#","tracks":{"main":"#)?;
    let main = file.track()?;
    check(
        main.starts.len() == stages && main.checkpoints.len() == gates,
        "unexpected main route",
    )?;
    let mut tracks = vec![main];
    if file.take(r#","bonuses":"#) {
        tracks.extend(file.array(File::track)?);
    }
    check(
        tracks.len() == 1 + bonus_gates.len()
            && tracks[1..]
                .iter()
                .zip(bonus_gates)
                .all(|(t, &n)| t.starts.len() == 1 && t.checkpoints.len() == n),
        "unexpected bonus routes",
    )?;
    // SV_ZoneScanF skips allowBhop.
    file.expect(r#"},"globalRegions":{"#)?;
    if file.take(r#""allowBhop":"#) {
        file.array(File::region)?;
    }
    file.expect("}}")?;
    check(file.0.is_empty(), "trailing zone data")?;
    Ok((cap, tracks))
}

struct File<'a>(&'a str);

impl<'a> File<'a> {
    fn take(&mut self, token: &str) -> bool {
        if let Some(rest) = self.0.strip_prefix(token) {
            self.0 = rest;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        check(self.take(token), "unexpected local zone schema")
    }

    fn scalar(&mut self) -> Result<&'a str> {
        let end = self
            .0
            .find([',', '}', ']'])
            .ok_or("truncated zone number")?;
        let (value, rest) = self.0.split_at(end);
        self.0 = rest;
        Ok(value)
    }

    fn number(&mut self) -> Result<f32> {
        let n = self.scalar()?.parse::<f32>()?;
        check(n.abs() <= 32768., "invalid zone coordinate")?;
        Ok(n)
    }

    fn string(&mut self) -> Result<&'a str> {
        self.expect("\"")?;
        let (value, rest) = self.0.split_once('"').ok_or("truncated zone string")?;
        self.0 = rest;
        Ok(value)
    }

    fn array<T>(&mut self, item: impl Fn(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        self.expect("[")?;
        let mut out = vec![item(self)?];
        while self.take(",") {
            out.push(item(self)?);
        }
        self.expect("]")?;
        Ok(out)
    }

    fn region(&mut self) -> Result<(Region, Option<String>)> {
        self.expect(r#"{"points":"#)?;
        let points = self.array(|f| {
            f.expect("[")?;
            let x = f.number()?;
            f.expect(",")?;
            let y = f.number()?;
            f.expect("]")?;
            Ok([x, y])
        })?;
        self.expect(r#","bottom":"#)?;
        let bottom = self.number()?;
        self.expect(r#","height":"#)?;
        let height = self.number()?;
        let target = if self.take(r#","teleDestTargetname":"#) {
            let name = self.string()?;
            check(
                !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
                "bad restart target",
            )?;
            self.expect(r#","safeHeight":"#)?;
            self.number()?;
            Some(name.to_owned())
        } else {
            None
        };
        self.expect("}")?;
        Ok((Region::new(points, bottom, height)?, target))
    }

    fn regions(&mut self) -> Result<Vec<Region>> {
        self.expect(r#"{"regions":"#)?;
        let regions = self.array(|f| Ok(f.region()?.0))?;
        self.expect("}")?;
        Ok(regions)
    }

    fn track(&mut self) -> Result<Track> {
        self.expect(r#"{"zones":{"segments":["#)?;
        let mut starts = vec![];
        let mut checkpoints = vec![];
        loop {
            self.expect(r#"{"limitStartGroundSpeed":"#)?;
            self.scalar()?.parse::<bool>()?;
            let ordered = self.take(r#","checkpointsRequired":true,"checkpointsOrdered":true"#);
            if !ordered {
                self.expect(r#","checkpointsRequired":false,"checkpointsOrdered":false"#)?;
            }
            // Zone_AddTrack: checkpoint zero is the segment's start.
            self.expect(r#","checkpoints":[{"regions":["#)?;
            let (region, target) = self.region()?;
            starts.push(Start {
                regions: vec![region],
                target: target.ok_or("missing restart target")?,
                position: None,
            });
            self.expect("]}")?;
            while self.take(",") {
                check(ordered, "unsupported optional or unordered checkpoint")?;
                checkpoints.push(Checkpoint(self.regions()?));
            }
            self.expect("]")?;
            if self.take(r#","cancel":"#) {
                // sh_zones.qc only loads globalRegions.cancel. Garden's
                // segment-level cancel is metadata, not a timer boundary.
                self.array(File::regions)?;
            }
            if self.take(r#","name":"#) {
                self.string()?;
            }
            self.expect("}")?;
            if !self.take(",") {
                break;
            }
        }
        self.expect(r#"],"end":"#)?;
        let ends = self.regions()?;
        self.expect("}")?;
        let staged = self.take(r#","stagesEndAtStageStarts":true"#);
        if !staged && !self.take(r#","stagesEndAtStageStarts":false"#) {
            self.expect(r#","defragModifiers":0"#)?;
        }
        check(
            starts.len() == 1 || (staged && checkpoints.is_empty()),
            "unsupported staged route",
        )?;
        if self.take(r#","bhopEnabled":"#) {
            self.scalar()?.parse::<bool>()?;
        }
        self.expect("}")?;
        Ok(Track {
            starts,
            checkpoints,
            ends,
        })
    }
}
