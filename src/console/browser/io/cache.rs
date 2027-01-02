// SPDX-License-Identifier: GPL-2.0-or-later
//! Disposable, direct-mapped slots. All filesystem work runs on workers. A
//! collision is a miss, never a different rider/map. No profile, PB or replay
//! metadata is written; a cached preview never masquerades as a full page.
use super::{Browser, Key, Page, Rank, catalogue};
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
};

const PIXELS: usize = 64 * 64 * 4;
const DIR: &str = "cache/menu-v1";
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum Item {
    Main(String, usize),
    Avatar(String),
}
pub(super) enum Hit {
    Main(String, usize, Vec<Rank>),
    Avatar(String, Vec<u8>),
}
impl Item {
    fn slot(&self, dir: &Path) -> (PathBuf, String, usize, u64) {
        let mut hash = DefaultHasher::new();
        self.hash(&mut hash);
        let (kind, count, key, cap, ttl) = match self {
            Item::Avatar(id) => ("a", 1024, id.clone(), PIXELS, 6 * 3600),
            Item::Main(id, source) => ("m", 4096, format!("{source}:{id}"), 512, 600),
        };
        let slot = dir.join(format!("{kind}{}", hash.finish() % count));
        (slot, key, cap, ttl)
    }
    fn store(&self, dir: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let (path, key, cap, _) = self.slot(dir);
        if bytes.len() > cap || key.len() > 128 || key.contains('\n') {
            return Ok(());
        }
        fs::create_dir_all(dir)?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp)?;
        let result = (|| {
            writeln!(file, "{} {key}", crate::play::record::now())?;
            file.write_all(bytes)?;
            drop(file);
            fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
    fn load(&self, dir: &Path, now: u64) -> Option<Hit> {
        let (path, key, cap, ttl) = self.slot(dir);
        let data = catalogue::file(&path, cap + 160)?;
        let end = data.iter().position(|&b| b == b'\n')?;
        let (stamp, id) = std::str::from_utf8(&data[..end]).ok()?.split_once(' ')?;
        if id != key || now.checked_sub(stamp.parse().ok()?)? >= ttl {
            return None;
        }
        let payload = &data[end + 1..];
        match self {
            Item::Avatar(id) if payload.len() == PIXELS => {
                Some(Hit::Avatar(id.clone(), payload.to_vec()))
            }
            Item::Main(map, source) => {
                let mut lines = std::str::from_utf8(payload).ok()?.lines();
                let count: usize = lines.next()?.parse().ok()?;
                if count > 3 {
                    return None;
                }
                let mut rows = Vec::new();
                for _ in 0..count {
                    let mut fields = lines.next()?.splitn(4, '\t');
                    let rank = fields.next()?.parse().ok()?;
                    let ms = fields.next()?.parse().ok()?;
                    let avatar = fields.next()?;
                    let name = fields.next()?;
                    if !(1..=3).contains(&rank) || !(1..=864000000).contains(&ms) || name.len() > 64
                    {
                        return None;
                    }
                    rows.push(Rank::new(rank, ms, name, super::super::handle(avatar)));
                }
                if lines.next().is_some() {
                    return None;
                }
                Some(Hit::Main(map.clone(), *source, rows))
            }
            _ => None,
        }
    }
}
fn encode(page: &Page) -> String {
    use std::fmt::Write;
    let mut out = format!("{}\n", page.rows.len().min(3));
    for r in page.rows.iter().take(3) {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}",
            r.rank,
            r.ms,
            r.avatar.as_deref().unwrap_or_default(),
            r.name
        );
    }
    out
}
pub(super) fn save(reply: &super::Reply) {
    let dir = Path::new(DIR);
    match reply {
        super::Reply::Board(
            Key {
                map,
                route: (0, 0),
                offset: 0,
                source,
            },
            Ok(page),
        ) => {
            let _ = Item::Main(map.clone(), *source).store(dir, encode(page).as_bytes());
        }
        super::Reply::Avatar(id, Ok(pixels)) => {
            let _ = Item::Avatar(id.clone()).store(dir, pixels);
        }
        _ => (),
    }
}
pub(super) fn read(items: Vec<Item>) -> Vec<Hit> {
    let now = crate::play::record::now();
    items
        .iter()
        .filter_map(|item| item.load(Path::new(DIR), now))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::browser::catalogue::Map;
    use crate::play::record::now;

    #[test]
    fn bounded_previews_preserve_ties_expire_and_reject_wrong_keys() {
        let dir = std::env::temp_dir().join(format!("wosnext-preview-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let main = Item::Main("surf_test".into(), 2);
        let avatar = Item::Avatar("123456789abc".into());
        let board = Page {
            rows: [1, 1, 3, 4]
                .into_iter()
                .map(|n| Rank::new(n, n as u64 * 1000, "Rider", Some("123456789abc".into())))
                .collect(),
            routes: vec![(0, 1)],
            total: 4,
            leader: Some(1000),
        };
        main.store(&dir, encode(&board).as_bytes()).unwrap();
        let Some(Hit::Main(id, source, rows)) = main.load(&dir, now()) else {
            panic!()
        };
        assert_eq!((id.as_str(), source), ("surf_test", 2));
        assert_eq!(rows.iter().map(|r| r.rank).collect::<Vec<_>>(), [1, 1, 3]);
        assert_eq!(rows[0].avatar.as_deref(), Some("123456789abc"));
        assert!(main.load(&dir, now() + 600).is_none());
        let other = Item::Main("surf_test".into(), 1);
        fs::rename(main.slot(&dir).0, other.slot(&dir).0).unwrap();
        assert!(other.load(&dir, now()).is_none());
        main.store(&dir, b"3\n1\t2000\t-\ttest\n").unwrap();
        assert!(main.load(&dir, now()).is_none());
        avatar.store(&dir, &[9; PIXELS]).unwrap();
        assert!(
            matches!(avatar.load(&dir,now()), Some(Hit::Avatar(_, v)) if v.len()==PIXELS && v[0]==9)
        );
        assert!(avatar.load(&dir, now() + 21600).is_none());
        avatar.store(&dir, &[0; 4]).unwrap();
        assert!(avatar.load(&dir, now()).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cached_batch_tracks_current_view_and_cannot_replace_a_live_reply() {
        let mut b = Browser::new(true);
        b.go(1);
        b.replace_maps(
            (0..60)
                .map(|i| Map {
                    public: i != 1,
                    ..Map::new(&format!("surf_{i:02}"))
                })
                .collect(),
        );
        let items = b.cache_items();
        assert_eq!(items.len(), b.layout.rows + 1);
        assert!(!items.contains(&Item::Main("surf_01".into(), 0)));
        b.scroll.jump(30.);
        assert!(b.cache_items().iter().all(|i| !items.contains(i)));
        b.maps[0].podium_checked[0] = true;
        b.apply_cache(vec![
            Hit::Main("surf_00".into(), 0, vec![Rank::new(1, 100, "stale", None)]),
            Hit::Main("surf_01".into(), 0, vec![]),
        ]);
        assert!(b.maps[0].podium[0].is_empty() && !b.maps[1].podium_checked[0]);
        b.apply_cache(vec![Hit::Main(
            "surf_30".into(),
            0,
            vec![Rank::new(1, 100, "new", Some("123456789abc".into()))],
        )]);
        assert!(
            b.cache_items()
                .contains(&Item::Avatar("123456789abc".into()))
        );
        assert!(!b.cache_items().contains(&Item::Main("surf_30".into(), 0)));
        assert!(b.board().is_none());
    }
}

impl Browser {
    pub(super) fn cache_items(&self) -> Vec<Item> {
        let mut batch = Vec::new();
        let mut add = |item| {
            if !self.io.missed.contains(&item) && !batch.contains(&item) {
                batch.push(item);
            }
        };
        if self.page == 1 && !self.drawer() {
            for map in self
                .visible_maps()
                .chain(self.nearby_maps())
                .filter(|m| m.public)
            {
                if !map.podium_checked[self.source] {
                    add(Item::Main(map.id.clone(), self.source));
                }
            }
        }
        let mut portrait = |id: &String| {
            if !self.io.has_portrait(id) {
                add(Item::Avatar(id.clone()));
            }
        };
        if self.page == 1 && !self.drawer() {
            for id in self
                .visible_maps()
                .chain(self.nearby_maps())
                .flat_map(|m| &m.podium[self.source])
                .filter_map(|r| r.avatar.as_ref())
            {
                portrait(id);
            }
        }
        if self.page < 2
            && !self.roster
            && let Some(Ok(page)) = self.board()
        {
            for id in page
                .rows
                .iter()
                .skip(self.board_first)
                .take(self.layout.board_rows)
                .filter_map(|r| r.avatar.as_ref())
            {
                portrait(id);
            }
        }
        if self.missions() {
            if self.story.standings {
                for leader in self
                    .book()
                    .leaders
                    .iter()
                    .skip(self.story.leader_first)
                    .take(self.layout.rows)
                {
                    portrait(&leader.who);
                }
            }
            if let Some(Ok(page)) = self.mission_times() {
                for id in page.rows.iter().take(3).filter_map(|r| r.avatar.as_ref()) {
                    portrait(id);
                }
            }
        }
        if (self.missions() || self.page == super::super::ACCOUNT)
            && let Some(id) = self.story.public.avatar()
        {
            portrait(id);
        }
        if self.people_open() {
            for id in self
                .people
                .iter()
                .skip(self.people_first)
                .take(self.layout.people_rows)
                .filter_map(|&i| self.players[i].avatar.as_ref())
            {
                portrait(id);
            }
        }
        batch
    }
    pub(super) fn apply_cache(&mut self, hits: Vec<Hit>) {
        for hit in hits {
            match hit {
                Hit::Main(id, source, rows) => {
                    self.io.missed.remove(&Item::Main(id.clone(), source));
                    if let Ok(i) = self.maps.binary_search_by(|m| m.id.cmp(&id))
                        && self.maps[i].public
                        && !self.maps[i].podium_checked[source]
                    {
                        self.maps[i].podium[source] = rows;
                        self.maps[i].podium_checked[source] = true;
                    }
                }
                Hit::Avatar(id, bytes) => {
                    self.io.missed.remove(&Item::Avatar(id.clone()));
                    if !self.io.has_portrait(&id) {
                        self.io.avatars.put(id, Some(bytes), 128, 64, 64);
                    }
                }
            }
        }
    }
}
