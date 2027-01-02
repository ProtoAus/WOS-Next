// SPDX-License-Identifier: GPL-2.0-or-later
//! An opt-in social layer, independent of the player ABI, movement and recordings.
pub mod arena;
mod client;
pub mod cup;
mod directory;
pub use directory::Activity;
#[cfg(feature = "relay")]
pub mod relay;
mod wire;

pub use client::{Client, Ghost, GuestSession, Member, Status};
pub use wire::{Pose, valid_chat};
pub const CAPACITY: usize = 32;
pub const DEFAULT_SIZE: usize = 8;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Chosen by the operator/player, never by the invitation or a remote peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Local,
    Lan,
    /// Public unicast, explicitly enabled directory protocol.
    Internet,
}
impl Scope {
    fn permits(self, ip: std::net::IpAddr) -> bool {
        use std::net::IpAddr::{V4, V6};
        match (self, ip) {
            (Self::Local, V4(ip)) => ip.is_loopback(),
            (Self::Lan, V4(ip)) => ip.is_private(),
            // Conservative public unicast policy shared with tools/invitations.py.
            // Exclude special-use blocks in full, including anycast exceptions.
            (Self::Internet, V4(ip)) => {
                !ip.is_private()
                    && !ip.is_loopback()
                    && !ip.is_link_local()
                    && !ip.is_documentation()
                    && !matches!(
                        ip.octets(),
                        [0 | 224..=255, ..]
                            | [100, 64..=127, ..]
                            | [192, 0, 0, _]
                            | [192, 88, 99, _]
                            | [198, 18 | 19, ..]
                    )
            }
            (Self::Internet, V6(ip)) => {
                let [first, second, ..] = ip.segments();
                (0x2000..=0x3fff).contains(&first)
                    && !matches!(
                        (first, second),
                        (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                    )
            }
            _ => false,
        }
    }

    fn address(self, dir: &std::path::Path) -> Result<std::net::SocketAddr> {
        use std::net::SocketAddr;
        let bytes = wire::invite_file(&dir.join("address"), 64, false)?;
        let text = std::str::from_utf8(&bytes)?.trim();
        let addr: SocketAddr = text.parse()?;
        if text.contains('%') || !self.permits(addr.ip()) || addr.port() == 0 {
            return Err("address outside the requested scope".into());
        }
        Ok(addr)
    }
}

/// Whether the owner of this Ed25519 key signed exactly these bytes.
pub fn signed(key: &[u8; 32], text: &[u8], signature: &[u8; 64]) -> bool {
    use ring::signature::{ED25519, UnparsedPublicKey};
    UnparsedPublicKey::new(&ED25519, key)
        .verify(text, signature)
        .is_ok()
}

/// For keys that only this player may know. False without a source of them.
pub fn random(bytes: &mut [u8]) -> bool {
    getrandom::fill(bytes).is_ok()
}

/// Close code: the same person's previous session has not timed out yet.
pub(crate) const STILL_HERE: u32 = 2;
fn transport(directory_client: bool) -> std::sync::Arc<quinn::TransportConfig> {
    // The per-stream ceiling is fixed at connection setup. Only a negotiated
    // arena lane raises the connection window to fit snapshots in flight.
    let stream = if directory_client {
        wire::arena::UPDATE as u32
    } else {
        8192
    };
    let mut t = quinn::TransportConfig::default();
    t.max_concurrent_bidi_streams(1u32.into())
        .max_concurrent_uni_streams(0u32.into())
        .max_idle_timeout(Some(quinn::VarInt::from_u32(6000).into()))
        .keep_alive_interval(Some(std::time::Duration::from_secs(2)))
        .stream_receive_window(stream.into())
        .receive_window(8192u32.into())
        .send_window(8192)
        .datagram_receive_buffer_size(Some(8192))
        .datagram_send_buffer_size(4096);
    t.into()
}

#[cfg(test)]
mod tests {
    use super::Scope;
    #[test]
    fn scope_is_explicit_disjoint_and_never_accepts_wildcards() {
        for (ip, scope) in [
            ("127.0.0.1", Some(Scope::Local)),
            ("10.0.0.1", Some(Scope::Lan)),
            ("172.16.1.5", Some(Scope::Lan)),
            ("172.31.255.2", Some(Scope::Lan)),
            ("192.168.2.1", Some(Scope::Lan)),
            ("0.0.0.0", None),
            ("::", None),
            ("::1", None),
            ("::ffff:192.168.1.1", None),
            ("172.32.0.1", Some(Scope::Internet)),
            ("2600:1234:5555::99", Some(Scope::Internet)),
            ("0.0.0.1", None),
            ("100.127.255.255", None),
            ("192.0.0.9", None),
            ("192.88.99.1", None),
            ("198.18.0.1", None),
            ("198.19.255.255", None),
            ("198.51.100.1", None),
            ("203.0.113.1", None),
            ("240.0.0.1", None),
            ("::ffff:172.32.0.1", None),
            ("64:ff9b::1", None),
            ("2001::1", None),
            ("2001:1ff::1", None),
            ("2001:db8::1", None),
            ("2002::1", None),
            ("3fff:fff::1", None),
            ("fc00::1", None),
            ("fe80::1", None),
            ("ff02::1", None),
            ("192.0.2.1", None),
            ("224.0.0.1", None),
            ("169.254.1.1", None),
            ("255.255.255.255", None),
            ("100.64.0.1", None),
        ] {
            for mode in [Scope::Local, Scope::Lan, Scope::Internet] {
                assert_eq!(
                    mode.permits(ip.parse().unwrap()),
                    scope == Some(mode),
                    "{ip}"
                );
            }
        }
    }
}
