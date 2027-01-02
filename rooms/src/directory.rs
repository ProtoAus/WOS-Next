// SPDX-License-Identifier: GPL-2.0-or-later
//! Optional directory protocol. The existing practice protocol has no
//! activity frame, no extra datagram bytes and no cross-map announcements.
use super::{
    arena::{BUILD, Mode},
    wire::{PROTOCOL, Sample},
};

// V3 echoes the recipient's committed map boundary on the ordered stream.
// Older readers cannot safely distinguish queued chat after A -> B -> A.
// V4 carries two RGB values with presence, not in each movement datagram.
// V6: explicit global/map/direct chat and batched per-recipient pose datagrams.
// Never reinterpret an older client's map-private message as global.
pub(crate) const DIRECTORY: &[u8; PROTOCOL.len()] = b"WSR6/private/map-browser!";
// A guest's random reconnection handle is never an invitation credential.
pub(crate) const GUEST: &[u8; PROTOCOL.len()] = b"WSR6/visitor/map-browser!";
pub(crate) const ACTIVITY: u8 = 6;
pub(crate) const MAX_ACTIVITY: usize = 240;

// A public random seat label, unrelated to a credential or persistent handle.
pub(crate) fn roster_label(label: &str) -> Option<&str> {
    (label.len() == 32
        && label
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
    .then_some(label)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    pub map: String,
    pub build: [u8; 32],
    pub paint: [u32; 2],
    pub gear: u8,
    pub route: Option<(u16, u16)>,
    pub epoch: u32,
}
// A lobby spectator is not on a map. Epochs count local loads, not a
// global generation, so two riders' counters need not equal each other.
fn share_map(sender: u32, viewer: u32, same_name: bool, same_build: bool) -> bool {
    sender != 0 && viewer != 0 && same_name && same_build
}
impl Activity {
    pub(crate) fn arena_mode(&self) -> Option<Mode> {
        if self.epoch == 0 || self.build != BUILD {
            return None;
        }
        Mode::from_key(&self.map)
    }
    pub fn same_map(&self, other: &Self) -> bool {
        share_map(
            self.epoch,
            other.epoch,
            self.map == other.map,
            self.build == other.build,
        )
    }
    pub(crate) fn encode(&self) -> String {
        use std::fmt::Write;
        let mut s = format!("{} {} ", self.epoch, self.map);
        for b in self.build {
            write!(s, "{b:02x}").unwrap()
        }
        write!(
            s,
            " {:06x}{:06x} {}",
            self.paint[0], self.paint[1], self.gear
        )
        .unwrap();
        if let Some((t, l)) = self.route {
            write!(s, " {t} {l}").unwrap()
        }
        s
    }
    pub(crate) fn decode(s: &str) -> Option<Self> {
        let mut parts = s.split(' ');
        let epoch = parts.next()?.parse::<u32>().ok()?;
        let map = parts.next()?;
        if epoch == 0
            || !(1..=128).contains(&map.len())
            || !map
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        {
            return None;
        }
        let digest = parts.next()?;
        if digest.len() != 64 || !digest.is_ascii() {
            return None;
        }
        let mut build = [0; 32];
        for (i, b) in build.iter_mut().enumerate() {
            *b = u8::from_str_radix(&digest[2 * i..2 * i + 2], 16).ok()?;
        }
        // These names are reserved for the pinned authoritative matches.
        if Mode::from_key(map).is_some() && build != BUILD {
            return None;
        }
        let finish = parts.next()?;
        if finish.len() != 12 || !finish.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let paint = [
            u32::from_str_radix(&finish[..6], 16).ok()?,
            u32::from_str_radix(&finish[6..], 16).ok()?,
        ];
        let gear = match parts.next()?.as_bytes() {
            [n @ b'0'..=b'3'] => n - b'0',
            _ => return None,
        };
        let route = if let Some(t) = parts.next() {
            Some((t.parse().ok()?, parts.next()?.parse().ok()?))
        } else {
            None
        };
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            map: map.into(),
            build,
            paint,
            gear,
            route,
            epoch,
        })
    }
}

// Reliable activity and datagrams can arrive in either order. The relay
// validates the sender epoch, then stamps the recipient's current epoch too.
// In-flight frames cannot leak across a fast A -> B -> A.
pub(crate) const RECORD: usize = super::wire::SAMPLE_BYTES + 8;
// Below QUIC's minimum path MTU, including its headers and authentication tag.
pub(crate) const BATCH: usize = 18;

pub(crate) fn encode(s: Sample, from: u32, to: u32) -> Vec<u8> {
    let mut bytes = s.encode();
    if from != 0 {
        bytes.extend(from.to_le_bytes());
        bytes.extend(to.to_le_bytes());
    }
    bytes
}
pub(crate) fn decode(bytes: &[u8], directory: bool) -> Option<(Sample, u32, u32)> {
    if !directory {
        return Some((Sample::decode(bytes)?, 0, 0));
    }
    let (body, epochs) = bytes.split_at_checked(super::wire::SAMPLE_BYTES)?;
    let from = u32::from_le_bytes(epochs.get(..4)?.try_into().ok()?);
    let to = u32::from_le_bytes(epochs.get(4..)?.try_into().ok()?);
    (from != 0).then_some((Sample::decode(body)?, from, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_build_and_route() {
        let a = Activity {
            map: "a".repeat(128),
            build: [255; 32],
            paint: [0xffffff, 0x123456],
            gear: 3,
            epoch: u32::MAX,
            route: Some((65535, 65535)),
        };
        assert!(a.encode().len() <= MAX_ACTIVITY);
        assert_eq!(Activity::decode(&a.encode()), Some(a.clone()));
        let mut b = a.clone();
        b.route = None;
        b.paint = [0, 0];
        assert_eq!(Activity::decode(&b.encode()), Some(b.clone()));
        b.gear = 4;
        assert!(Activity::decode(&b.encode()).is_none());
        assert!(a.same_map(&b));
        assert!(Activity::decode(&a.encode().replace("ffffff123456", "not_a_colour")).is_none());
        b.build[0] = 0;
        assert!(!a.same_map(&b));
        for text in [
            "",
            "1",
            "0 test",
            "3 ../file 0",
            &format!("{} x", a.encode()),
        ] {
            assert!(Activity::decode(text).is_none())
        }
    }
}
