// SPDX-License-Identifier: GPL-2.0-or-later
//! Local Steam metadata only. Map-supplied strings never select a library,
//! game directory or archive. Do not log paths or retain account metadata.
use crate::pack::bounded;
use std::{
    env,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const MAX_LIBRARIES: usize = 32;
const MAX_METADATA: usize = 2 << 20;

// Valve KeyValues 1 subset shared by libraryfolders.vdf and appmanifest_*.acf.
// Keep order, and distinguish keys in child objects (e.g. nested "apps").
#[derive(Default)]
struct Fields(Vec<(String, Value)>);
enum Value {
    Text(String),
    Group(Fields),
}
impl Fields {
    fn get(&self, name: &str) -> Option<&Value> {
        let mut found = self.0.iter().filter(|(k, _)| k.eq_ignore_ascii_case(name));
        let value = &found.next()?.1;
        found.next().is_none().then_some(value)
    }
    fn text(&self, name: &str) -> Option<&str> {
        match self.get(name)? {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }
}
struct Reader<'a> {
    rest: &'a str,
    remaining: usize,
}
impl Reader<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start();
        while self.rest.starts_with("//") {
            self.rest = self
                .rest
                .split_once('\n')
                .map_or("", |(_, s)| s.trim_start());
        }
    }
    fn word(&mut self) -> Option<String> {
        self.space();
        if let Some(tail) = self.rest.strip_prefix('"') {
            let mut chars = tail.chars();
            let mut word = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '"' => {
                        self.rest = chars.as_str();
                        return Some(word);
                    }
                    '\\' if chars.as_str().starts_with(['\\', '"']) => word.push(chars.next()?),
                    _ => word.push(c),
                }
                if word.len() > 4096 {
                    return None;
                }
            }
            None
        } else {
            let n = self
                .rest
                .find(|c: char| c.is_whitespace() || matches!(c, '{' | '}' | '"'))
                .unwrap_or(self.rest.len());
            if !(1..=4096).contains(&n) {
                return None;
            }
            let word = self.rest[..n].to_owned();
            self.rest = &self.rest[n..];
            Some(word)
        }
    }
    fn group(&mut self, depth: usize) -> Option<Fields> {
        if depth > 12 {
            return None;
        }
        self.space();
        self.rest = self.rest.strip_prefix('{')?;
        let mut fields = Fields::default();
        loop {
            self.space();
            if let Some(tail) = self.rest.strip_prefix('}') {
                self.rest = tail;
                return Some(fields);
            }
            self.remaining = self.remaining.checked_sub(1)?;
            let key = self.word()?;
            self.space();
            let value = if self.rest.starts_with('{') {
                Value::Group(self.group(depth + 1)?)
            } else {
                Value::Text(self.word()?)
            };
            fields.0.push((key, value));
        }
    }
}
fn metadata(path: &Path, kind: &str) -> Option<Fields> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_METADATA as u64 {
        return None;
    }
    let data = bounded(path, MAX_METADATA).ok()?;
    let mut r = Reader {
        rest: std::str::from_utf8(&data)
            .ok()?
            .trim_start_matches('\u{feff}'),
        remaining: 32_768,
    };
    if !r.word()?.eq_ignore_ascii_case(kind) {
        return None;
    }
    let fields = r.group(1)?;
    r.space();
    r.rest.is_empty().then_some(fields)
}

fn roots() -> Vec<PathBuf> {
    if let Some(paths) = env::var_os("WOS_STEAM_ROOTS") {
        // Exclusive override, including an empty list: never fall back to HOME.
        return env::split_paths(&paths).take(MAX_LIBRARIES).collect();
    }
    let mut roots = vec![];
    #[cfg(unix)]
    if let Some(path) = env::var_os("XDG_DATA_HOME") {
        roots.push(PathBuf::from(path).join("Steam"));
    }
    #[cfg(unix)]
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        for suffix in [
            ".local/share/Steam",
            ".steam/steam",
            ".steam/root",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        ] {
            roots.push(home.join(suffix));
        }
    }
    #[cfg(windows)]
    for key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(path) = env::var_os(key) {
            roots.push(PathBuf::from(path).join("Steam"));
        }
    }
    roots
}

fn library(root: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    if !matches!(root.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
    {
        return None; // Do not probe device paths or network shares from a VDF.
    }
    let s = root.to_str()?;
    if !root.is_absolute()
        || s.starts_with("//")
        || s.starts_with("\\\\")
        || s.chars().any(char::is_control)
    {
        return None;
    }
    let apps = if root.ends_with("steamapps") {
        root.to_owned()
    } else {
        root.join("steamapps")
    };
    if !apps.is_dir() {
        return None;
    }
    apps.canonicalize().ok()
}

#[derive(Default)]
pub(super) struct Libraries {
    apps: Vec<PathBuf>,
    pub invalid: usize,
}
impl Libraries {
    pub fn get() -> &'static Self {
        static LIBRARIES: OnceLock<Libraries> = OnceLock::new();
        LIBRARIES.get_or_init(|| Self::discover(roots()))
    }
    fn add(&mut self, path: &Path) {
        if self.apps.len() < MAX_LIBRARIES
            && let Some(root) = library(path)
            && !self.apps.contains(&root)
        {
            self.apps.push(root);
        }
    }
    fn discover(roots: Vec<PathBuf>) -> Self {
        let mut libs = Self::default();
        for root in roots {
            libs.add(&root);
        }
        // Only top-level installations may advertise additional libraries.
        for root in 0..libs.apps.len() {
            let file = libs.apps[root].join("libraryfolders.vdf");
            if !file.exists() {
                continue;
            }
            let Some(folders) = metadata(&file, "libraryfolders") else {
                libs.invalid += 1;
                continue;
            };
            for (_, value) in folders
                .0
                .into_iter()
                .filter(|(k, _)| k.parse::<u32>().is_ok())
                .take(MAX_LIBRARIES)
            {
                let path = match &value {
                    Value::Text(s) => Some(s.as_str()),
                    Value::Group(g) => g.text("path"),
                };
                if let Some(path) = path {
                    libs.add(Path::new(path));
                }
            }
        }
        libs
    }
    pub fn len(&self) -> usize {
        self.apps.len()
    }
    // Prefer authoritative manifests, then conventional install names when no
    // manifest exists (e.g. a manually relocated, read-only legacy library).
    pub fn games(&self, game: &Game) -> Vec<PathBuf> {
        let mut found = vec![];
        for &id in game.ids {
            for apps in &self.apps {
                let path = apps.join(format!("appmanifest_{id}.acf"));
                if let Some(app) = metadata(&path, "AppState")
                    && app.text("appid").and_then(|s| s.parse::<u32>().ok()) == Some(id)
                    && let Some(name) = app.text("installdir")
                {
                    install(&mut found, apps, name);
                }
            }
        }
        for apps in &self.apps {
            if !apps
                .join(format!("appmanifest_{}.acf", game.ids[0]))
                .exists()
            {
                for name in game.fallback {
                    install(&mut found, apps, name);
                }
            }
        }
        found
    }
}

fn install(found: &mut Vec<PathBuf>, apps: &Path, name: &str) {
    if name.trim().is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
    {
        return;
    }
    let dir = apps.join("common").join(name);
    if dir.is_dir() && !dir.is_symlink() && !found.contains(&dir) {
        found.push(dir);
    }
}

pub(super) struct Game {
    pub title: &'static str,
    ids: &'static [u32],
    fallback: &'static [&'static str],
    pub packs: &'static [&'static str],
    pub loose: &'static [&'static str],
}
pub(super) const GAMES: &[Game] = &[
    Game {
        title: "Momentum Mod",
        ids: &[1802710, 669270],
        fallback: &["Momentum Mod Playtest", "Momentum Mod"],
        packs: &["mount/hl2", "mount/ep1", "mount/ep2"],
        loose: &["momentum", "platform"],
    },
    Game {
        title: "Counter-Strike: Source",
        ids: &[240],
        fallback: &["Counter-Strike Source"],
        packs: &["cstrike/cstrike_pak"],
        loose: &["cstrike"],
    },
    Game {
        title: "Half-Life 2",
        ids: &[220, 380, 420],
        fallback: &["Half-Life 2"],
        packs: &[
            "hl2/hl2_misc",
            "hl2/hl2_textures",
            "episodic/ep1_pak",
            "ep2/ep2_pak",
        ],
        loose: &[],
    },
    // Source 2's game/csgo directory is not a Source 1 mount.
    Game {
        title: "CS:GO Legacy",
        ids: &[4465480, 730],
        fallback: &["csgo legacy", "Counter-Strike Global Offensive"],
        packs: &["csgo/pak01"],
        loose: &["csgo"],
    },
    Game {
        title: "Portal",
        ids: &[400],
        fallback: &["Portal"],
        packs: &["portal/portal_pak"],
        loose: &[],
    },
    Game {
        title: "Portal 2",
        ids: &[620],
        fallback: &["Portal 2"],
        packs: &["portal2/pak01"],
        loose: &[],
    },
    Game {
        title: "Team Fortress 2",
        ids: &[440],
        fallback: &["Team Fortress 2"],
        packs: &["tf/tf2_misc", "tf/tf2_textures"],
        loose: &[],
    },
];
