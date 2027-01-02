// SPDX-License-Identifier: GPL-2.0-or-later
//! Only the local regular-file catalogue can mark a map playable. Legacy
//! aliases group Maps rows and artwork, never room membership or times.
use super::{Rank, Route};
use crate::{maps, paths};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Tile {
    page: u16,
    cell: u16,
    height: u32,
    key: u32,
}
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Mode {
    Surf,
    Bhop,
}
impl Mode {
    fn parse(mode: &str) -> Option<Self> {
        match mode {
            "surf" => Some(Self::Surf),
            "bhop" => Some(Self::Bhop),
            _ => None,
        }
    }
}
/// Shared slugs, not vector positions: inserting a room-only map can move
/// every subsequent row. The first member is always a real catalogue entry.
pub struct Edition {
    pub ids: Arc<[String]>,
    pub index: usize,
    #[cfg(feature = "menu-web")]
    explicit: bool,
}
#[derive(Default)]
pub struct Map {
    pub id: String,
    pub name: String,
    pub installed: bool,
    #[cfg(feature = "rooms")]
    pub(super) arena_mismatch: bool,
    /// Installed timer routes only. Local timing does not imply verification.
    pub timed: Vec<(usize, usize)>,
    pub local_timer: bool,
    pub public: bool,
    #[cfg(feature = "menu-web")]
    pub(crate) offer: Option<maps::install::Offer>,
    #[cfg(feature = "menu-web")]
    pub(super) missing_zone: bool,
    pub mode: Option<Mode>,
    pub edition: Option<Edition>,
    pub(super) momentum: bool,
    pub(super) css: bool,
    pub tier: u8,
    pub stages: Option<u16>,
    pub bonuses: Option<u16>,
    pub tile: Option<Tile>,
    pub photo: Option<String>,
    pub podium: [Vec<Rank>; 3],
    /// Includes empty responses; scrolling back must not schedule another read.
    pub(super) podium_checked: [bool; 3],
}
impl Map {
    pub fn new(name: &str) -> Self {
        let id = name.to_ascii_lowercase();
        let mode = id
            .split_once('_')
            .filter(|(_, stem)| !stem.is_empty())
            .and_then(|(mode, _)| Mode::parse(mode));
        Self {
            id,
            mode,
            name: name.into(),
            ..Self::default()
        }
    }
    pub fn has_timer(&self) -> bool {
        if !self.timed.is_empty() || maps::compat::course(&self.id) {
            return true;
        }
        #[cfg(feature = "menu-web")]
        if !self.installed && self.offer.as_ref().is_some_and(maps::install::Offer::zoned) {
            return true;
        }
        false
    }
    pub fn family(&self) -> &str {
        self.edition.as_ref().map_or(&self.id, |e| &e.ids[0])
    }
    pub fn build_source(&self) -> &'static str {
        match (self.momentum, self.css) {
            (true, false) => "MOM",
            (false, true) => "CS:S",
            (true, true) => "MOM + CS:S",
            _ => "",
        }
    }
    #[cfg(feature = "menu-web")]
    pub fn art_parent(&self) -> Option<&str> {
        self.edition
            .as_ref()
            .filter(|e| e.explicit)
            .map(|e| e.ids[0].as_str())
    }
    pub fn routes(&self) -> Vec<Route> {
        [(0, 0)]
            .into_iter()
            .chain((1..=self.stages.unwrap_or(0)).map(|s| (0, s)))
            .chain((1..=self.bonuses.unwrap_or(0)).map(|b| (b, 0)))
            .collect()
    }
}

pub(super) fn file(path: &Path, cap: usize) -> Option<Vec<u8>> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > cap as u64 {
        return None;
    }
    wosnext::bounded(path, cap).ok()
}
pub(super) fn valid(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn tier(s: &str) -> u8 {
    s.parse().ok().filter(|&t| t <= 10).unwrap_or(0)
}
fn count(s: &str) -> Option<u16> {
    s.parse().ok().filter(|&n| n <= 512)
}

type Index = BTreeMap<String, Map>;
fn alias(parents: &mut BTreeMap<String, String>, name: &str, parent: &str) {
    let parent = parent.to_ascii_lowercase();
    let old = parents
        .entry(name.to_ascii_lowercase())
        .or_insert_with(|| parent.clone());
    if *old != parent {
        old.clear();
    }
}
fn read_metadata(text: &str, entries: &mut Index, parents: &mut BTreeMap<String, String>) {
    let mut stamps = BTreeMap::new();
    let mut layout: BTreeMap<u16, BTreeMap<u16, String>> = BTreeMap::new();
    for line in text.lines().take(65536).filter(|s| s.len() <= 1024) {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        match fields.as_slice() {
            ["#", "hdds", p, size, h, key] => {
                if let (Ok(p), Ok(size), Ok(h), Ok(key)) = (
                    p.parse::<u16>(),
                    size.parse::<u32>(),
                    h.parse::<u32>(),
                    key.parse::<u32>(),
                ) && (96..=2016).contains(&h)
                    && h % 96 == 0
                    && size == 128 + 960 * h
                    && key <= 0xffffff
                {
                    stamps.insert(p, (h, key));
                }
            }
            [
                "meta",
                name,
                t,
                _,
                st,
                bn,
                _,
                _,
                uuid,
                _,
                _,
                _,
                _,
                page,
                cell,
            ] => {
                let id = name.to_ascii_lowercase();
                let pos = page.parse::<u16>().ok().zip(cell.parse::<u16>().ok());
                if let Some((p, c)) = pos {
                    layout.entry(p).or_default().insert(c, id.clone());
                }
                if !valid(name) || entries.len() >= 65536 {
                    continue;
                }
                let m = entries.entry(id).or_insert_with(|| Map::new(name));
                if m.tier == 0 {
                    m.tier = tier(t)
                }
                m.stages = count(st);
                m.bonuses = count(bn);
                if uuid.len() == 36 && uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
                    m.photo = Some(uuid.to_string())
                }
                if let Some((page, cell)) = pos
                    && let Some(&(height, key)) = stamps.get(&page)
                    && u32::from(cell) < height / 96 * 12
                {
                    m.tile = Some(Tile {
                        page,
                        cell,
                        height,
                        key,
                    })
                }
            }
            ["variant", parent, name] if valid(parent) && valid(name) => {
                alias(parents, name, parent);
            }
            _ => (),
        }
    }
    // Recompute the legacy layout marker; a stale mapping must never show the
    // wrong picture. It is a consistency check, not a signature.
    let mut keys = BTreeMap::new();
    for (page, cells) in layout {
        use std::fmt::Write;
        let mut rows = String::new();
        for (cell, name) in cells {
            let _ = writeln!(rows, "{cell} {name}");
        }
        let d = wosnext::digest(rows.as_bytes());
        keys.insert(page, u32::from_be_bytes([0, d[0], d[1], d[2]]));
    }
    for m in entries.values_mut() {
        m.tile = m.tile.filter(|t| keys.get(&t.page) == Some(&t.key));
    }
}
fn public_list(
    text: &str,
    entries: &mut Index,
    parents: &mut BTreeMap<String, String>,
    _live: bool,
) {
    let mut lines = text.lines();
    if lines.next() != Some("FTESURF-MAPDL 1") {
        return;
    }
    #[cfg(feature = "menu-web")]
    let mut seen = BTreeSet::new();
    // Never issue an offer from a truncated inventory: an unseen row can
    // conflict with it. Even malformed or disabled rows reserve their slug.
    if _live && lines.clone().nth(32768).is_some() {
        return;
    }
    for line in lines.take(32768) {
        let mut fields = line.split_ascii_whitespace();
        let (Some("dl"), Some(name)) = (fields.next(), fields.next()) else {
            continue;
        };
        if !valid(name) {
            continue;
        }
        let id = name.to_ascii_lowercase();
        #[cfg(feature = "menu-web")]
        if _live && !seen.insert(id.clone()) {
            if let Some(m) = entries.get_mut(&id) {
                m.offer = None;
            }
            continue;
        }
        if line.len() > 512 {
            continue;
        }
        let v: Vec<_> = line.split_ascii_whitespace().collect();
        // Current MAPDL v1 adds zoned, enabled, mode_enabled and an
        // optional Ahop bit after `of`. Older exports stop before/after `of`.
        if !matches!(v.len(), 10 | 11 | 14 | 15)
            || v.len() >= 14 && v[11..].iter().any(|s| !matches!(*s, "0" | "1"))
            || entries.len() >= 65536
        {
            continue;
        }
        let Some(mode) = Mode::parse(v[2]) else {
            continue;
        };
        let m = entries.entry(id.clone()).or_insert_with(|| Map::new(name));
        m.public = true;
        m.mode = Some(mode);
        #[cfg(feature = "menu-web")]
        if _live {
            m.offer = maps::install::Offer::from_row(&v);
        }
        m.momentum = v[3].contains(['m', 'b']);
        m.css = v[3].contains('k');
        if tier(v[4]) != 0 {
            m.tier = tier(v[4])
        }
        if let Some(&parent) = v.get(10) {
            if parent == "-" {
                // An explicit standalone entry supersedes stale local aliases.
                parents.remove(&id);
            } else if valid(parent) {
                alias(parents, &id, parent);
            }
        }
    }
}

/// Peel only complete, terminal release markers, never a version number,
/// a word containing a marker, or the entire map name after its mode prefix.
fn edition_stem(mut id: &str) -> &str {
    while let Some((base, "remix" | "css" | "fix" | "ksf")) = id.rsplit_once('_') {
        if base.is_empty() || base.ends_with('_') || Mode::parse(base).is_some() {
            break;
        }
        id = base;
    }
    id
}

/// Explicit one-hop links take priority, including a conflict (empty parent)
/// which must not be "repaired" by guessing. Never invent a missing BSP.
pub(super) fn editions(entries: &mut Index, parents: &BTreeMap<String, String>) {
    let roots: BTreeSet<_> = parents.values().collect();
    let mut groups = BTreeMap::<(Mode, String), Vec<String>>::new();
    for (id, map) in entries.iter() {
        let Some(mode) = map.mode else { continue };
        let root = match parents.get(id) {
            Some(parent) => parent.as_str(),
            None if roots.contains(id) => continue,
            None => edition_stem(id),
        };
        if root.is_empty() || root == id || parents.contains_key(root) {
            continue;
        }
        if let Some(base) = entries.get(root) {
            if base.mode != Some(mode) || base.css && !base.momentum || map.momentum && !map.css {
                continue;
            }
        } else if root != edition_stem(id) {
            continue;
        }
        groups
            .entry((mode, root.to_owned()))
            .or_default()
            .push(id.clone());
    }
    for ((_, root), mut ids) in groups {
        if entries.contains_key(&root) {
            ids.insert(0, root);
        } else {
            // Suffix-only siblings: prefer the one unambiguous Momentum build.
            if ids.len() < 2 {
                continue;
            }
            let mut candidates = ids.iter().enumerate().filter(|(_, id)| {
                let m = &entries[*id];
                m.momentum && !m.css
            });
            if let Some((i, _)) = candidates.next() {
                if candidates.next().is_some() {
                    continue;
                }
                ids.swap(0, i);
            }
        }
        let ids: Arc<[String]> = ids.into();
        for (index, id) in ids.iter().enumerate() {
            entries.get_mut(id).unwrap().edition = Some(Edition {
                ids: ids.clone(),
                index,
                #[cfg(feature = "menu-web")]
                explicit: parents.get(id) == Some(&ids[0]),
            });
        }
    }
}
fn inherit_art(entries: &mut Index, parents: &BTreeMap<String, String>) {
    for (name, parent) in parents {
        if let Some(p) = entries.get(parent) {
            let (mode, tile, photo) = (p.mode, p.tile, p.photo.clone());
            if let Some(m) = entries.get_mut(name)
                && m.mode == mode
            {
                m.tile = m.tile.or(tile);
                if m.photo.is_none() {
                    m.photo = photo
                }
            }
        }
    }
}

pub fn load(remote: Option<&[u8]>) -> Result<Vec<Map>, String> {
    let root = Path::new(paths::root());
    let mut entries = Index::new();
    let mut parents = BTreeMap::new();
    if let Some(data) = file(&root.join("data/mapmeta.txt"), 8 << 20) {
        read_metadata(&String::from_utf8_lossy(&data), &mut entries, &mut parents)
    }
    let local = file(&root.join("data/mapdl.txt"), 4 << 20);
    for (live, bytes) in [(false, local.as_deref()), (true, remote)] {
        if let Some(bytes) = bytes
            && let Ok(text) = std::str::from_utf8(bytes)
        {
            public_list(text, &mut entries, &mut parents, live)
        }
    }
    inherit_art(&mut entries, &parents);
    entries.retain(|_, m| m.public);
    for (name, _path) in maps::catalog().map_err(|_| "Could not scan maps/")? {
        let m = entries
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| Map::new(&name));
        m.installed = true;
        m.name = name;
        // Advisory only: the level loader checks the actual bytes again at admission.
        #[cfg(feature = "rooms")]
        if m.id == surf_rooms::arena::MAP {
            m.arena_mismatch = file(&_path, 512 << 20)
                .is_none_or(|bytes| wosnext::digest(&bytes) != surf_rooms::arena::BUILD);
        }
        let dir = paths::course_maps(&m.id);
        m.local_timer = !maps::compat::course(&m.id) || maps::compat::local_revision(&dir, &m.id);
        let course = if !m.local_timer {
            crate::course::Course::load(&dir, &m.id)
        } else {
            crate::course::Course::load_local(&dir, &m.id)
        };
        if let Ok(course) = course {
            m.timed = course.legs();
        }
        #[cfg(feature = "menu-web")]
        if m.timed.is_empty() && m.offer.as_ref().is_some_and(maps::install::Offer::zoned) {
            m.missing_zone = dir
                .join(format!("zones/local/{}.json", m.id))
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
        }
    }
    editions(&mut entries, &parents);
    // Optional, public-data-only batch export. No fetching one board per map.
    let snapshot = file(&root.join("data/podium.tsv"), 8 << 20).or_else(|| {
        if paths::portable() {
            None
        } else {
            file(Path::new(".local/map-picker/podium.tsv"), 8 << 20)
        }
    });
    if let Some(data) = snapshot
        && let Ok(text) = std::str::from_utf8(&data)
    {
        podiums(text, &mut entries);
    }
    Ok(entries.into_values().collect())
}
fn podiums(text: &str, entries: &mut Index) {
    let mut lines = text.lines();
    if lines.next() != Some("WOS-PODIUM 1") {
        return;
    }
    for line in lines.take(100000).filter(|l| l.len() <= 512) {
        let v: Vec<_> = line.split('\t').collect();
        if let [map, source, r, ms, name, avatar] = v.as_slice()
            && let Some(m) = entries.get_mut(*map).filter(|m| m.public)
            && let Ok(source) = source.parse::<usize>()
            && let Some(rows) = m.podium.get_mut(source)
            && let Ok(rank) = r.parse::<u32>()
            && rank == rows.len() as u32 + 1
            && rank <= 3
            && let Ok(ms) = ms.parse::<u64>()
            && (1..=864000000).contains(&ms)
            && !name.is_empty()
            && name.len() <= 128
        {
            rows.push(Rank::new(rank, ms, name, super::handle(avatar)));
        }
    }
}

#[derive(Default)]
pub(super) struct Atlas {
    page: Option<(u16, u32, Vec<u8>)>,
}
impl Atlas {
    pub fn tile(&mut self, t: Tile) -> Option<Vec<u8>> {
        let size = 128 + 960 * t.height as usize;
        if self
            .page
            .as_ref()
            .is_none_or(|(page, key, _)| *page != t.page || *key != t.key)
        {
            let path = Path::new(paths::root()).join(format!("gfx/mapthumbs/hd{}.dds", t.page));
            let data = file(&path, size)?;
            self.page = Some((t.page, t.key, data));
        }
        extract(&self.page.as_ref()?.2, t)
    }
}
fn extract(bytes: &[u8], t: Tile) -> Option<Vec<u8>> {
    if bytes.len() != 128 + 960 * t.height as usize || bytes.len() < 128 {
        return None;
    }
    let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
    if &bytes[..4] != b"DDS "
        || word(4) != 124
        || word(12) != t.height
        || word(16) != 1920
        || word(28) > 1
        || &bytes[32..36] != b"WOSM"
        || word(36) != 1
        || word(40) != t.key
        || word(20) as usize != bytes.len() - 128
        || word(76) != 32
        || &bytes[84..88] != b"DXT1"
    {
        return None;
    }
    let cell = t.cell as usize;
    let first = 128 + cell / 12 * 24 * 3840 + cell % 12 * 320;
    let mut data = Vec::with_capacity(7680);
    for i in 0..24 {
        let start = first + i * 3840;
        data.extend_from_slice(bytes.get(start..start + 320)?)
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edition_links_support_multiple_variants_and_suffixes() {
        let mut e = Index::new();
        let mut parents = BTreeMap::new();
        read_metadata(
            "variant surf_e surf_e_fix\nvariant surf_stale surf_stale_css",
            &mut e,
            &mut parents,
        );
        public_list(
            concat!(
                "FTESURF-MAPDL 1\n",
                "dl surf_a_css surf k 2 20 2026 0 0 2 surf_a 1 1 1\n",
                "dl surf_a surf km 1 10 2026 0 1 2 - 1 1 1\n",
                "dl surf_b surf m 1 10 2026 0 1 2\n",
                "dl surf_b_ksf surf km 1 10 2026 0 1 2 surf_b\n",
                "dl surf_c surf m 1 10 2026 0 1 2\n",
                "dl surf_c_css surf k 1 10 2026 0 1 2\n",
                "dl surf_d surf m 1 10 2026 0 1 2\n",
                "dl surf_d_css surf k 1 10 2026 0 1 2 surf_d\n",
                "dl surf_d_fix surf k 1 10 2026 0 1 2 surf_d\n",
                "dl surf_f surf k 1 10 2026 0 1 2 surf_absent\n",
                "dl surf_g_remix surf m 1 10 2026 0 1 2 -\n",
                "dl surf_g_css surf k 1 10 2026 0 1 2 -\n",
                "dl surf_stale surf m 1 10 2026 0 1 2 - 1 1 1\n",
                "dl surf_stale_css surf k 1 10 2026 0 1 2 - 1 1 1\n",
                "dl surf_invalid surf k 1 10 2026 0 1 2 surf_b 1 1 x\n",
            ),
            &mut e,
            &mut parents,
            true,
        );
        for slug in ["surf_e", "surf_e_fix", "surf_d_remix_ksf"] {
            e.insert(
                slug.into(),
                Map {
                    installed: true,
                    ..Map::new(slug)
                },
            );
        }
        editions(&mut e, &parents);
        for (mom, css) in [
            ("surf_a", "surf_a_css"),
            ("surf_b", "surf_b_ksf"),
            ("surf_c", "surf_c_css"),
            ("surf_e", "surf_e_fix"),
            ("surf_g_remix", "surf_g_css"),
            ("surf_stale", "surf_stale_css"),
        ] {
            assert_eq!(e[mom].edition.as_ref().unwrap().ids.as_ref(), [mom, css]);
            assert_eq!(e[css].family(), mom);
        }
        assert_eq!(
            e["surf_d"].edition.as_ref().unwrap().ids.as_ref(),
            ["surf_d", "surf_d_css", "surf_d_fix", "surf_d_remix_ksf"]
        );
        assert!(e["surf_d_remix_ksf"].installed && !e["surf_d_remix_ksf"].public);
        assert_eq!(e["surf_d_remix_ksf"].build_source(), "");
        assert!(e["surf_f"].edition.is_none());
        assert!(!e.contains_key("surf_invalid"));
        assert!(!e["surf_e_fix"].public);
        assert_eq!(e["surf_a_css"].tier, 2);
    }
    #[test]
    fn catalogue_mode_and_conflicts_win_over_filename_guesses() {
        let mut e = Index::new();
        let mut parents = BTreeMap::new();
        read_metadata(
            "variant surf_a surf_a_fix\nvariant surf_b surf_a_fix\nvariant surf_b surf_a_css",
            &mut e,
            &mut parents,
        );
        public_list(
            concat!(
                "FTESURF-MAPDL 1\n",
                "dl surf_a surf m 1 10 2026 0 1 2\n",
                "dl surf_b surf m 1 10 2026 0 1 2\n",
                "dl surf_a_fix surf k 1 10 2026 0 1 2\n",
                "dl surf_a_css surf k 1 10 2026 0 1 2\n",
                "dl surf_a_remix surf m 1 10 2026 0 1 2 -\n",
                "dl surf_a_ksf surf k 1 10 2026 0 1 2 surf_unknown\n",
                "dl surf_c surf k 1 10 2026 0 1 2\n",
                "dl surf_c_fix surf k 1 10 2026 0 1 2\n",
                "dl surf_x_remix surf m 1 10 2026 0 1 2 -\n",
                "dl surf_x_css surf m 1 10 2026 0 1 2 -\n",
                "dl jump bhop k 1 10 2026 0 1 2 surf_a 1 1 1\n",
                "dl nope kz k 1 10 2026 0 1 2 -\n",
            ),
            &mut e,
            &mut parents,
            true,
        );
        editions(&mut e, &parents);
        assert!(!e.contains_key("nope"));
        assert_eq!(e["jump"].mode, Some(Mode::Bhop));
        #[cfg(feature = "menu-web")]
        assert!(e["jump"].offer.as_ref().unwrap().zoned());
        assert_eq!(e["surf_a_css"].family(), "surf_b");
        assert_eq!(e.values().filter(|m| m.edition.is_some()).count(), 2);
    }
    #[test]
    fn local_suffixes_are_exact_and_never_invent_a_build_or_source() {
        let mut e: Index = [
            "Surf_Dunes",
            "surf_dunes_CSS",
            "surf_dunes_fix",
            "surf_dunes_ksf",
            "surf_dunes_remix",
            "surf_dunes_remix_fix_ksf",
            "surf_dunes_fixed",
            "surf_dunes_fix2",
            "surf_dunes_css_v2",
            "surf_dunes_remixed",
            "surf_dunes__fix",
            "surf_dunes2",
            "surf_css",
            "surf_fix",
            "surf_ksf",
            "surf_alone_css",
            "surf_twins_fix",
            "surf_twins_css",
            "bhop_dunes",
            "bhop_dunes_css",
            "kz_dunes",
            "kz_dunes_fix",
        ]
        .into_iter()
        .map(|name| {
            let m = Map {
                installed: true,
                ..Map::new(name)
            };
            (m.id.clone(), m)
        })
        .collect();
        editions(&mut e, &BTreeMap::new());
        assert_eq!(e["surf_dunes"].edition.as_ref().unwrap().ids.len(), 6);
        assert_eq!(e["surf_dunes_remix_fix_ksf"].family(), "surf_dunes");
        assert_eq!(e["surf_dunes_css"].name, "surf_dunes_CSS");
        assert_eq!(e["surf_twins_fix"].family(), "surf_twins_css");
        assert!(!e.contains_key("surf_twins"));
        assert_eq!(e["bhop_dunes_css"].family(), "bhop_dunes");
        assert_eq!(e.values().filter(|m| m.edition.is_some()).count(), 10);
        assert!(e.values().all(|m| !m.public && m.build_source().is_empty()));
    }
    #[test]
    fn variants_only_inherit_art() {
        let mut e = Index::new();
        let mut aliases = BTreeMap::new();
        read_metadata(
            "meta surf_a 3 0 5 2 0 1 3dda47d8-8579-44ea-93d0-ea318576b133 1 rank - - - -\nvariant surf_a surf_b",
            &mut e,
            &mut aliases,
        );
        public_list(
            "FTESURF-MAPDL 1\ndl surf_b surf m 1 1 2026 0 1 0 surf_a\ndl bad;quit surf m 3 0 0 0 0 0",
            &mut e,
            &mut aliases,
            true,
        );
        inherit_art(&mut e, &aliases);
        assert_eq!(e.len(), 2);
        assert_eq!(e["surf_b"].photo, e["surf_a"].photo);
        assert_eq!(e["surf_b"].stages, None);
        assert_eq!(e["surf_b"].tier, 1);
        assert!(!e["surf_b"].installed);
    }
    #[test]
    fn podium_is_source_scoped_and_contiguous() {
        let mut entries = Index::new();
        entries.insert(
            "a".into(),
            Map {
                public: true,
                ..Map::new("a")
            },
        );
        entries.insert("b".into(), Map::new("b"));
        podiums(
            "WOS-PODIUM 1\na\t0\t1\t5000\tName\t0123456789ab\na\t0\t3\t5432\tGap\t-\na\t1\t1\t8000\tOther\t-\nb\t0\t1\t999\tLocal\t-",
            &mut entries,
        );
        assert_eq!(entries["a"].podium[0].len(), 1);
        assert_eq!(
            entries["a"].podium[0][0].avatar.as_deref(),
            Some("0123456789ab")
        );
        assert_eq!(entries["a"].podium[1][0].ms, 8000);
        assert!(entries["b"].podium[0].is_empty());
    }
    #[test]
    #[cfg(feature = "menu-web")]
    fn downloads_require_a_unique_live_entry() {
        let mut e = Index::new();
        let mut parents = BTreeMap::new();
        let one = "FTESURF-MAPDL 1\ndl surf_a surf m 1 33 2026-01-01 0 0 0 - 0 1 1\n";
        public_list(one, &mut e, &mut parents, false);
        assert!(e["surf_a"].offer.is_none());
        public_list(one, &mut e, &mut parents, true);
        assert!(!e["surf_a"].offer.as_ref().unwrap().zoned());
        let two = format!("{one}dl Surf_A surf m 2 34 2026-01-01 0 0 0 - 0 1 1\n");
        public_list(&two, &mut e, &mut parents, true);
        assert!(e["surf_a"].offer.is_none());
    }
    #[test]
    #[cfg(feature = "menu-web")]
    fn live_duplicates_deny_an_offer_even_when_one_row_is_malformed_or_disabled() {
        let valid = "dl bhop_Demo bhop m 2 500 2026-10-11 0 0 0 - 1 1 1 1";
        for bad in [
            "dl BHOP_demo",
            "dl bhop_demo bhop m 2 500 2026-10-11 0 0 0 - 1 1 0 1",
            "dl bhop_demo kz m 2 500 2026-10-11 0 0 0 - 1 1 1",
            "dl bhop_demo bhop m 2 500 2026-10-11 0 0 0 - 1 x 1",
        ] {
            for rows in [format!("{valid}\n{bad}"), format!("{bad}\n{valid}")] {
                let mut entries = Index::new();
                public_list(
                    &format!("FTESURF-MAPDL 1\n{rows}"),
                    &mut entries,
                    &mut BTreeMap::new(),
                    true,
                );
                assert!(entries.values().all(|m| m.offer.is_none()));
            }
        }
    }
    #[test]
    fn atlas_bounds() {
        let mut b = vec![0u8; 128 + 960 * 96];
        let len = b.len() as u32;
        for (i, n) in [
            (4, 124u32),
            (12, 96),
            (16, 1920),
            (20, len - 128),
            (36, 1),
            (40, 7),
            (44, len),
            (76, 32),
        ] {
            b[i..i + 4].copy_from_slice(&n.to_le_bytes())
        }
        b[..4].copy_from_slice(b"DDS ");
        b[32..36].copy_from_slice(b"WOSM");
        b[84..88].copy_from_slice(b"DXT1");
        *b.last_mut().unwrap() = 123;
        let t = Tile {
            page: 2,
            cell: 11,
            height: 96,
            key: 7,
        };
        assert_eq!(extract(&b, t).unwrap()[7679], 123);
        for bad in [Tile { key: 6, ..t }, Tile { cell: 12, ..t }] {
            assert!(extract(&b, bad).is_none())
        }
        b.pop();
        assert!(extract(&b, t).is_none());
    }
}
