// SPDX-License-Identifier: GPL-2.0-or-later
//! A place in a tournament must survive a crash or a reboot. A linked player
//! or an invited member is the same person again by their own ticket. A guest
//! is nobody in particular, so remember which guest: only while a tournament
//! keeps a place, only for that server, and never for long.
use std::{
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
use surf_rooms::{
    GuestSession,
    cup::{Phase, Snapshot},
};

const FILE: &str = "cfg/tournament.seat";
// As long as the server keeps it. Refreshed while connected.
const LIFE: Duration = Duration::from_secs(20 * 60);
const AGAIN: Duration = Duration::from_secs(60);
const HOLD: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
pub(super) struct Place {
    kept: bool,
    seen: Option<Instant>,
    written: Option<Instant>,
}
impl Place {
    pub(super) fn update(
        &mut self,
        cup: &Snapshot,
        invitation: &Path,
        guest: Option<&GuestSession>,
        now: Instant,
    ) {
        self.seen = Some(now);
        let kept = cup.list.iter().any(|l| l.seat)
            || cup.room.as_ref().is_some_and(|m| {
                m.phase != Phase::Winner && m.rider(cup.me).is_some_and(|r| r.seated && !r.out)
            });
        let changed = std::mem::replace(&mut self.kept, kept) != kept;
        if !kept {
            if changed || self.written.take().is_some() {
                let _ = fs::remove_file(FILE);
            }
            return;
        }
        if self
            .written
            .is_none_or(|at| now.saturating_duration_since(at) > AGAIN)
            && let Some(key) = guest.and_then(GuestSession::secret)
        {
            self.written = Some(now);
            let _ = save(Path::new(FILE), invitation, key);
        }
    }
    /// Joining can be refused for a moment: a full lobby, an expired ticket.
    /// With a place waiting, keep asking. Never after being removed.
    pub(super) fn worth_retrying(&self, problem: Option<&str>, now: Instant) -> bool {
        self.kept
            && problem.is_some_and(|p| p.starts_with("The lobby is full"))
            && self
                .seen
                .is_some_and(|at| now.saturating_duration_since(at) < HOLD)
    }
}

fn save(file: &Path, invitation: &Path, key: [u8; 32]) -> std::io::Result<()> {
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    private(file, format!("{hex}\n{}", invitation.display()).as_bytes())
}
/// Whole or not at all, and for this user only.
pub(super) fn private(file: &Path, text: &[u8]) -> std::io::Result<()> {
    let temp = file.with_extension("tmp");
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let _ = fs::remove_file(&temp);
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.write(true).create_new(true).open(&temp)?;
    out.write_all(text)?;
    drop(out);
    fs::rename(&temp, file)
}

pub(super) fn restore(invitation: &str) -> Option<GuestSession> {
    load(Path::new(FILE), invitation)
}
fn load(file: &Path, invitation: &str) -> Option<GuestSession> {
    let meta = file.symlink_metadata().ok()?;
    let fresh = meta.modified().ok()?.elapsed().is_ok_and(|age| age < LIFE);
    #[cfg(unix)]
    let private = std::os::unix::fs::MetadataExt::mode(&meta) & 0o077 == 0;
    #[cfg(not(unix))]
    let private = true;
    if !meta.is_file() || !private || !fresh {
        let _ = fs::remove_file(file);
        return None;
    }
    let text = String::from_utf8(wosnext::bounded(file, 8192).ok()?).ok()?;
    let (hex, path) = text.split_once('\n')?;
    if path != invitation || hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut key = [0; 32];
    for (i, v) in key.iter_mut().enumerate() {
        *v = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(GuestSession::restored(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_guest_is_remembered_privately_briefly_and_for_one_server() {
        let dir = std::env::temp_dir().join(format!("wos-seat-{}", std::process::id()));
        let file = dir.join("cfg/tournament.seat");
        let key = [0xa7; 32];
        save(&file, Path::new("online"), key).unwrap();
        save(&file, Path::new("online"), key).unwrap();
        assert_eq!(load(&file, "online").unwrap().secret(), Some(key));
        assert!(load(&file, "elsewhere").is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(load(&file, "online").is_none() && !file.exists());
        }
        save(&file, Path::new("online"), key).unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - LIFE)
            .unwrap();
        assert!(load(&file, "online").is_none() && !file.exists());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn only_a_kept_place_keeps_asking() {
        let now = Instant::now();
        let refused = Some("The lobby is full or needs another version of the game");
        let mut place = Place {
            seen: Some(now),
            ..Default::default()
        };
        assert!(!place.worth_retrying(refused, now));
        place.kept = true;
        assert!(place.worth_retrying(refused, now));
        assert!(!place.worth_retrying(Some("Removed from room"), now));
        assert!(!place.worth_retrying(refused, now + HOLD));
    }
}
