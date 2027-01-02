// SPDX-License-Identifier: GPL-2.0-or-later
//! Who a guest is in the rankings: a secret of their own in cfg/, and the name
//! they chose. A linked player needs neither. Copying the game folder copies
//! both, deleting the file starts over.
use crate::console::browser::greeting::UNNAMED;
use std::path::Path;

const FILE: &str = "cfg/racer.key";

pub(super) struct Racer {
    pub secret: [u8; 32],
    pub name: String,
    saved: bool,
}
impl Racer {
    /// Nothing is written before a server with rankings is met.
    pub fn load() -> Option<Self> {
        if let Some(known) = read(Path::new(FILE)) {
            return Some(known);
        }
        // Never replace a file that is there but cannot be read just now.
        if Path::new(FILE).symlink_metadata().is_ok() {
            return None;
        }
        let mut secret = [0; 32];
        surf_rooms::random(&mut secret).then_some(Self {
            secret,
            name: String::new(),
            saved: false,
        })
    }
    pub fn rename(&mut self, name: &str) {
        self.saved &= self.name == name;
        self.name = name.into();
        self.keep();
    }
    /// A new name from the console that can be used here as well.
    pub fn renamed(&self, name: &str) -> Option<String> {
        let new = name != self.name && name != UNNAMED;
        (new && surf_rooms::cup::ladder::valid_alias(name)).then(|| name.into())
    }
    pub fn keep(&mut self) {
        if !self.saved {
            self.saved = true;
            let hex: String = self.secret.iter().map(|b| format!("{b:02x}")).collect();
            let text = format!("{hex}\n{}\n", self.name);
            let _ = super::seat::private(Path::new(FILE), text.as_bytes());
        }
    }
}

fn read(file: &Path) -> Option<Racer> {
    if !file.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let text = String::from_utf8(wosnext::bounded(file, 256).ok()?).ok()?;
    let mut lines = text.lines();
    let hex = lines.next()?;
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut secret = [0; 32];
    for (i, v) in secret.iter_mut().enumerate() {
        *v = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    let name = lines
        .next()
        .filter(|s| surf_rooms::cup::ladder::valid_alias(s))
        .unwrap_or_default()
        .into();
    Some(Racer {
        secret,
        name,
        saved: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn the_same_player_again_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("wos-racer-{}", std::process::id()));
        let file = dir.join("racer.key");
        for (name, back) in [("Skye", "Skye"), ("", ""), ("not valid", "")] {
            let text = format!("{}\n{name}\n", "a7".repeat(32));
            super::super::seat::private(&file, text.as_bytes()).unwrap();
            let known = read(&file).unwrap();
            assert_eq!((known.secret, known.name.as_str()), ([0xa7; 32], back));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        for bad in ["", "a7", &"zz".repeat(32)] {
            fs::write(&file, bad).unwrap();
            assert!(read(&file).is_none());
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
