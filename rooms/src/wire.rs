// SPDX-License-Identifier: GPL-2.0-or-later
use super::{
    Result,
    directory::{ACTIVITY, MAX_ACTIVITY},
};
use quinn::{RecvStream, SendStream};
use std::{fs, io::Read, path::Path};

pub const PROTOCOL: &[u8] = b"WSR1/surf_anubis/practice";
pub const WELCOME: u8 = 1;
pub const JOIN: u8 = 2;
pub const LEAVE: u8 = 3;
pub const SAY: u8 = 4;
pub const NOTICE: u8 = 5;
// SAY stays map-local. GLOBAL, DIRECT and SENT require directory v6.
pub const GLOBAL: u8 = 7;
pub const DIRECT: u8 = 8;
pub const SENT: u8 = 9;
pub const CHAT: usize = 96;

pub fn valid_chat(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= CHAT && s.bytes().all(|c| (32..=126).contains(&c))
}

pub fn valid_name(s: &str) -> bool {
    (1..=16).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

pub fn course_id(text: &str) -> Result<[u8; 16]> {
    if text.len() != 16 || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("expected a 16-digit hex course ID".into());
    }
    Ok(text.as_bytes().try_into()?)
}

pub fn invite_file(path: &Path, max: u64, private: bool) -> Result<Vec<u8>> {
    #[cfg(windows)]
    if private {
        return Err("private room tickets and keys require ACL validation, unavailable on Windows; use a public guest profile".into());
    }
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
        return Err("room file is a reparse point".into());
    }
    if !meta.is_file() || meta.len() > max {
        return Err("invalid room file".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if private && meta.permissions().mode() & 0o077 != 0 {
            return Err("room keys and tickets must be private (chmod 600)".into());
        }
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err("oversized room file".into());
    }
    Ok(bytes)
}

pub fn ticket(path: &Path) -> Result<[u8; 32]> {
    invite_file(path, 32, true)?
        .try_into()
        .map_err(|_| "expected a 32 byte invitation".into())
}

// A single reliable ordered stream carries small membership and text frames.
// Never use a cancelable read_exact for individual frames in a select loop.
#[derive(Clone)]
pub struct Message(pub u8, pub u32, pub String);

impl Message {
    pub async fn read(rx: &mut RecvStream) -> Result<Self> {
        let mut head = [0; 6];
        rx.read_exact(&mut head).await?;
        let n = head[5] as usize;
        if n > if head[0] == ACTIVITY {
            MAX_ACTIVITY
        } else {
            CHAT
        } {
            return Err("oversize room message".into());
        }
        let mut text = vec![0; n];
        rx.read_exact(&mut text).await?;
        let s = String::from_utf8(text)?;
        let id = u32::from_le_bytes(head[1..5].try_into()?);
        if !match head[0] {
            JOIN | WELCOME => valid_name(&s) && id != 0,
            LEAVE => s.is_empty() && id != 0,
            SAY | NOTICE | GLOBAL => valid_chat(&s),
            DIRECT | SENT => id != 0 && valid_chat(&s),
            ACTIVITY => s.is_ascii(),
            _ => false,
        } {
            return Err("bad room message".into());
        }
        Ok(Self(head[0], id, s))
    }

    pub async fn send(&self, tx: &mut SendStream) -> Result<()> {
        if self.2.len() > MAX_ACTIVITY {
            return Err("oversize control".into());
        }
        let mut frame = [0; 6 + MAX_ACTIVITY];
        frame[0] = self.0;
        frame[1..5].copy_from_slice(&self.1.to_le_bytes());
        frame[5] = self.2.len() as u8;
        frame[6..6 + self.2.len()].copy_from_slice(self.2.as_bytes());
        tx.write_all(&frame[..6 + self.2.len()]).await?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub tick: u64,
    /// Presentation discontinuity, not an authorization or game-state flag.
    pub cut: u64,
    pub feet: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub ducked: bool,
}

impl Pose {
    pub fn valid(self) -> bool {
        self.feet.into_iter().all(|v| v.abs() <= 65536.)
            && self.pitch.abs() <= 90.
            && self.yaw.abs() <= 360.
    }

    pub fn between(self, b: Self, f: f32) -> Self {
        let delta = (b.yaw - self.yaw + 180.).rem_euclid(360.) - 180.;
        Self {
            feet: std::array::from_fn(|i| self.feet[i] + (b.feet[i] - self.feet[i]) * f),
            pitch: self.pitch + (b.pitch - self.pitch) * f,
            yaw: (self.yaw + delta * f) % 360.,
            ..if f < 0.5 { self } else { b }
        }
    }
}

// QUIC scopes sequence numbers to one association. The relay, not the sender,
// stamps the membership generation so a vacated slot cannot inherit a ghost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub id: u32,
    pub seq: u64,
    pub pose: Pose,
}

pub(crate) const SAMPLE_BYTES: usize = 49;
impl Sample {
    pub fn encode(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(SAMPLE_BYTES);
        self.append(&mut out);
        out
    }

    pub(crate) fn append(self, out: &mut Vec<u8>) {
        let p = self.pose;
        out.extend(self.id.to_le_bytes());
        for n in [self.seq, p.tick, p.cut] {
            out.extend(n.to_le_bytes());
        }
        for n in [p.feet[0], p.feet[1], p.feet[2], p.yaw, p.pitch] {
            out.extend(n.to_le_bytes());
        }
        out.push(p.ducked.into());
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != SAMPLE_BYTES || bytes[48] > 1 {
            return None;
        }
        let u = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        let f = |i: usize| f32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        let pose = Pose {
            tick: u(12),
            cut: u(20),
            feet: [f(28), f(32), f(36)],
            yaw: f(40),
            pitch: f(44),
            ducked: bytes[48] != 0,
        };
        pose.valid().then(|| Self {
            id: u32::from_le_bytes(bytes[..4].try_into().unwrap()),
            seq: u(4),
            pose,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_and_finite() {
        let mut p = Sample {
            id: 22,
            seq: 123,
            pose: Pose {
                feet: [1., -0., 57.],
                yaw: -170.,
                pitch: 16.,
                tick: 77,
                cut: 3,
                ducked: true,
            },
        };
        let mut bytes = p.encode();
        assert_eq!(Sample::decode(&bytes), Some(p));
        for n in 0..49 {
            assert!(Sample::decode(&bytes[..n]).is_none());
        }
        bytes[48] = 2;
        assert!(Sample::decode(&bytes).is_none());
        bytes.push(1);
        assert!(Sample::decode(&bytes).is_none());
        for bad in [f32::NAN, f32::INFINITY, -100000.] {
            p.pose.feet[2] = bad;
            assert!(Sample::decode(&p.encode()).is_none());
        }
        assert!(!valid_name("a;quit"));
        assert!(!valid_chat("a\nquit"));
        assert!(valid_chat("hello; this is plain text"));
        assert!(!valid_chat(&"a".repeat(CHAT + 1)));
    }
}
