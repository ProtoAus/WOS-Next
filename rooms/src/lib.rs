// SPDX-License-Identifier: GPL-2.0-or-later
//! An opt-in social layer, independent of the player ABI, movement and recordings.
mod client;
mod directory;
pub use directory::Activity;
#[cfg(feature = "relay")]
pub mod relay;
mod wire;

pub use client::{Client, Ghost, Member, Status};
pub use wire::{Pose, valid_chat};
pub const CAPACITY: usize = 32;
pub const DEFAULT_SIZE: usize = 8;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Chosen by the operator/player, never by the invitation or a remote peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Local,
    Lan,
}
impl Scope {
    fn permits(self, ip: std::net::IpAddr) -> bool {
        let std::net::IpAddr::V4(v4) = ip else {
            return false;
        };
        match self {
            Self::Local => v4.is_loopback(),
            Self::Lan => v4.is_private(),
        }
    }
}

fn transport() -> std::sync::Arc<quinn::TransportConfig> {
    let mut t = quinn::TransportConfig::default();
    t.max_concurrent_bidi_streams(1u32.into())
        .max_concurrent_uni_streams(0u32.into())
        .max_idle_timeout(Some(quinn::VarInt::from_u32(6000).into()))
        .keep_alive_interval(Some(std::time::Duration::from_secs(2)))
        .stream_receive_window(8192u32.into())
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
    fn scope_is_explicit_and_never_accepts_a_wildcard_or_public_ip() {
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
            ("172.32.0.1", None),
            ("192.0.2.1", None),
            ("224.0.0.1", None),
            ("169.254.1.1", None),
            ("255.255.255.255", None),
            ("100.64.0.1", None),
        ] {
            for mode in [Scope::Local, Scope::Lan] {
                assert_eq!(
                    mode.permits(ip.parse().unwrap()),
                    scope == Some(mode),
                    "{ip}"
                );
            }
        }
    }
}
