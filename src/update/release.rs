// SPDX-License-Identifier: GPL-2.0-or-later
//! Which release this is, and the signed note that names the newest one.
use super::Result;

/// "NUMBER TAG", given by the release scripts only. The number grows with
/// every release, so an old signed note can never bring an old version back.
const OWN: Option<&str> = option_env!("WOS_RELEASE");
/// The second key is a spare, in case the first is ever lost.
const KEYS: [&str; 2] = [
    "358f06858c6b295832251a4deb2825dc14b42fb46f7e0c6780db59704acc6ce9",
    "63fa13367c9e15d813bf9a8048284e3ba98ebe0f5c6c4bfebf7a05a2c5800576",
];
const HEAD: &str = "wos-next update 1";
const SYSTEM: &str = if cfg!(windows) {
    "windows-x64"
} else {
    "linux-x86_64"
};
pub const LIMIT: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub number: u32,
    pub tag: String,
}
impl Release {
    pub fn own() -> Option<Self> {
        Self::parse(OWN?)
    }
    pub fn parse(s: &str) -> Option<Self> {
        let (number, tag) = s.trim_end().split_once(' ')?;
        let valid = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-');
        (tag.starts_with('v') && tag.len() <= 40 && tag.bytes().all(valid)).then_some(())?;
        Some(Self {
            number: number.parse().ok().filter(|n| *n > 0)?,
            tag: tag.into(),
        })
    }
    pub fn line(&self) -> String {
        format!("{} {}", self.number, self.tag)
    }
    /// What a new program must answer before it may replace this one.
    pub fn report(&self) -> String {
        format!("wos-next release {}", self.line())
    }
    /// "alpha.5" says enough in the corner of a screen.
    pub fn short(&self) -> &str {
        self.tag.split_once('-').map_or(&self.tag, |(_, s)| s)
    }
    pub fn file(&self) -> String {
        let kind = if cfg!(windows) { "zip" } else { "tar.gz" };
        format!("WOS-Next-{}-{SYSTEM}.{kind}", self.tag)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub release: Release,
    pub size: usize,
    pub sha256: String,
}
impl Offer {
    /// The note ends with a signature over every byte before that line.
    pub fn read(text: &str) -> Result<Self> {
        let keys: &[&str] = match super::source::TEST {
            Some((_, key)) => &[key],
            None => &KEYS,
        };
        Self::signed(text, keys)
    }
    pub(super) fn signed(text: &str, keys: &[&str]) -> Result<Self> {
        let bad = || "The update note is not valid".to_string();
        let at = text.rfind("signature ").ok_or_else(bad)?;
        let (body, last) = text.split_at(at);
        let signature = hex::<64>(last["signature ".len()..].trim_end()).ok_or_else(bad)?;
        let genuine = keys
            .iter()
            .filter_map(|k| hex::<32>(k))
            .any(|key| surf_rooms::signed(&key, body.as_bytes(), &signature));
        if !genuine {
            return Err(bad());
        }
        let mut lines = body.lines();
        if lines.next() != Some(HEAD) {
            return Err(bad());
        }
        let release = lines
            .next()
            .and_then(|l| Release::parse(l.strip_prefix("release ")?))
            .ok_or_else(bad)?;
        let mut words = lines
            .find_map(|l| l.strip_prefix(SYSTEM)?.strip_prefix(' '))
            .ok_or("This release has no download for your system")?
            .split(' ');
        let size = words.next().and_then(|n| n.parse().ok()).ok_or_else(bad)?;
        let sha256 = words
            .next()
            .filter(|s| hex::<32>(s).is_some())
            .ok_or_else(bad)?
            .to_ascii_lowercase();
        if size > LIMIT {
            return Err(bad());
        }
        Ok(Self {
            release,
            size,
            sha256,
        })
    }
}

fn hex<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() != N * 2 || !s.is_ascii() {
        return None;
    }
    let mut out = [0; N];
    for (i, v) in out.iter_mut().enumerate() {
        *v = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}
