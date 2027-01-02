// SPDX-License-Identifier: GPL-2.0-or-later
//! The key this installation signs its official times with, and the words it
//! signs. A Steam account is linked to the key in the browser, as in the
//! original World of Surf; the game never sees a password or a SteamID.
//! The words are World of Surf's own (its `cl_account.qc` and `accounts.py`).
use crate::{Result, random};
use ring::{
    digest::{SHA256, digest},
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{fs, io::Write, path::Path};

/// SHA-256 of `WOS-Next account signing 1\n`: what World of Surf knows this
/// game's signatures by. Another game cannot pass its requests off as ours.
pub const GAME: &str = "bf592b67281f634d777e4be6232c01334664d915354f431ee702f975e0ecfd8a";
const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.as_bytes();
    if text.len() != 2 * N {
        return None;
    }
    let mut out = [0; N];
    for (out, pair) in out.iter_mut().zip(text.chunks(2)) {
        let digit = |c: u8| char::from(c).to_digit(16);
        *out = (digit(pair[0])? * 16 + digit(pair[1])?) as u8;
    }
    Some(out)
}
fn tagged(tag: &str, text: &str) -> String {
    hex(&digest(&SHA256, format!("{tag}{text}").as_bytes()).as_ref()[..16])
}

pub struct Key {
    pair: Ed25519KeyPair,
    pub public: String,
}
impl Key {
    fn new(seed: &[u8; 32]) -> Option<Self> {
        let pair = Ed25519KeyPair::from_seed_unchecked(seed).ok()?;
        let public = hex(pair.public_key().as_ref());
        Some(Self { pair, public })
    }
    /// The key in this file, if somebody linked an account here before.
    pub fn read(path: &Path) -> Result<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let seed = unhex(text.trim()).ok_or("the account key is damaged")?;
        Ok(Some(Self::new(&seed).ok_or("the account key is damaged")?))
    }
    /// A new key, kept in this file for its owner alone. Never replaces one.
    pub fn create(path: &Path) -> Result<Self> {
        let mut seed = [0; 32];
        if !random(&mut seed) {
            return Err("no randomness for a key".into());
        }
        let key = Self::new(&seed).ok_or("no key")?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(path)?;
        file.write_all(format!("{}\n", hex(&seed)).as_bytes())?;
        file.sync_all()?;
        Ok(key)
    }
    fn sign(&self, text: &str) -> String {
        hex(self.pair.sign(text.as_bytes()).as_ref())
    }
    /// A signed request, as fields of a form.
    fn proof(&self, server: &str, nonce: &str, kind: i32, keyed: bool) -> String {
        let keyed = u8::from(keyed);
        let text = format!(
            "FTESURF-ACCT 1\nserver {server}\nnonce {nonce}\nkind {kind}\nkey {keyed}\ncode {GAME}\n"
        );
        let (public, sig) = (&self.public, self.sign(&text));
        format!("pub={public}&sig={sig}&server={server}&keyed={keyed}&game={GAME}")
    }
    /// Who am I? Answers with the account this key is linked to.
    pub fn hello(&self, server: &str, nonce: &str) -> String {
        format!("nonce={nonce}&{}", self.proof(server, nonce, -2, false))
    }
    pub fn start(&self, server: &str, link: &Link) -> String {
        let nonce = tagged("ftesurf-start ", &format!("{} {}", link.code, link.opener));
        format!(
            "code={}&{}",
            link.code,
            self.proof(server, &nonce, -5, true)
        )
    }
    /// `number`: the four digits the page shows.
    pub fn confirm(&self, server: &str, link: &Link, pin: &str, number: &str) -> String {
        let nonce = tagged("ftesurf-confirm ", &format!("{} {pin}", link.code));
        let shown = tagged(
            "ftesurf-number ",
            &format!("{} {pin} {number}", link.opener),
        );
        format!(
            "tag={}&pin={pin}&shown={shown}&{}",
            link.tag(),
            self.proof(server, &nonce, -4, true)
        )
    }
    /// For one command tape, by the digest it ends with.
    pub fn run(&self, tape: &str) -> String {
        self.sign(&format!(
            "WOS-NEXT-RUN 1\nkey {}\nrun {tape}\n",
            self.public
        ))
    }
}

/// One attempt to link. Its secret is in the address the browser opens.
pub struct Link {
    opener: String,
    code: String,
}
impl Link {
    pub fn new() -> Option<Self> {
        let mut secret = [0; 12];
        random(&mut secret).then(|| Self::of(hex(&secret)))
    }
    fn of(opener: String) -> Self {
        let id = digest(&SHA256, format!("ftesurf-id {opener}").as_bytes());
        let letter = |&b: &u8| char::from(LETTERS[usize::from(b) % 32]);
        let code = id.as_ref()[..12].iter().map(letter).collect();
        Self { opener, code }
    }
    pub fn page(&self) -> String {
        format!("https://proto.bar/ftesurf/board/link?k={}", self.opener)
    }
    pub fn tag(&self) -> String {
        tagged("ftesurf-code ", &self.code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made by Python's cryptography package with World of Surf's own rules.
    #[test]
    fn says_exactly_what_world_of_surf_reads() {
        let key = Key::new(&[7; 32]).unwrap();
        let public = "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c";
        assert_eq!(key.public, public);
        let sig = "08795160d93a68074ed0837c8c7c0eabbd594caeb358c4e81e9a2ede60829fa5dd055882fb9d21747c11dc70aca8546ad5c3c744b6137b8d6555754cca007f0d";
        let (server, nonce) = ("203.0.113.5:44033", "ab".repeat(16));
        assert_eq!(
            key.hello(server, &nonce),
            format!("nonce={nonce}&pub={public}&sig={sig}&server={server}&keyed=0&game={GAME}")
        );
        let link = Link::of("0123456789abcdef01234567".into());
        assert_eq!(link.code, "Z8M9UHJYPZQ2");
        assert_eq!(link.tag(), "a29cf32136ef8f3e0dd0c2dcefda0ae8");
        assert!(link.page().ends_with("/link?k=0123456789abcdef01234567"));
        assert!(
            key.start(server, &link)
                .starts_with("code=Z8M9UHJYPZQ2&pub=")
        );
        let confirm = key.confirm(server, &link, "482913", "0042");
        assert!(confirm.starts_with(
            "tag=a29cf32136ef8f3e0dd0c2dcefda0ae8&pin=482913&shown=d2eba9677cd504cb5004f97c84811c7c&pub="
        ));
        assert_eq!(
            key.run(&"cd".repeat(32)),
            "32093810656958c8b2edee486a67b5eef115998baf3d303ef338f4e7ecd5b603a48dc89ad0ae212980a4808f750628758583675d0d118d4d6b4a34c75003e803"
        );
        let game = digest(&SHA256, b"WOS-Next account signing 1\n");
        assert_eq!(hex(game.as_ref()), GAME);
    }

    #[test]
    fn a_key_is_made_once_and_kept_for_its_owner() {
        let dir = std::env::temp_dir().join(format!("wos-account-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("account.key");
        assert!(Key::read(&path).unwrap().is_none());
        let key = Key::create(&path).unwrap();
        assert_eq!(Key::read(&path).unwrap().unwrap().public, key.public);
        assert!(Key::create(&path).is_err());
        #[cfg(unix)]
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&path).unwrap().permissions())
                & 0o777,
            0o600
        );
        fs::write(&path, "not a key").unwrap();
        assert!(Key::read(&path).is_err());
        assert_ne!(Link::new().unwrap().code, Link::new().unwrap().code);
        fs::remove_dir_all(dir).unwrap();
    }
}
