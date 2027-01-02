// SPDX-License-Identifier: GPL-2.0-or-later
//! One local connection per unknown private ticket. Never cache a credential.
use super::{Member, Path};

#[cfg(unix)]
fn parse(bytes: &[u8]) -> Option<Member> {
    let line = std::str::from_utf8(bytes.strip_suffix(b"\n")?).ok()?;
    let (handle, rest) = line.split_once(' ')?;
    let (name, roster) = match rest.split_once(' ') {
        None => (rest, None),
        Some((name, label)) => (
            name,
            Some(super::directory::roster_label(label)?.to_owned()),
        ),
    };
    if handle.len() != 12
        || !handle
            .bytes()
            .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        || !super::valid_name(name)
        || name.rsplit_once('-')?.1 != &handle[..5]
        || name.get(..5)?.eq_ignore_ascii_case("guest")
    {
        return None;
    }
    Some(Member {
        identity: super::Identity::Linked(handle.as_bytes().try_into().ok()?),
        name: name.into(),
        roster,
    })
}

#[cfg(unix)]
async fn exchange(socket: &Path, mut ticket: &[u8]) -> std::io::Result<Option<Member>> {
    use std::io::ErrorKind::WouldBlock;
    let stream = tokio::net::UnixStream::connect(socket).await?;
    while !ticket.is_empty() {
        stream.writable().await?;
        match stream.try_write(ticket) {
            Ok(0) => return Ok(None),
            Ok(n) => ticket = &ticket[n..],
            Err(e) if e.kind() == WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    // Require EOF after exactly one line. One spare byte detects overflow.
    let mut reply = [0; 12 + 1 + 16 + 1 + 32 + 1 + 1];
    let mut used = 0;
    while used < reply.len() {
        stream.readable().await?;
        match stream.try_read(&mut reply[used..]) {
            Ok(0) => return Ok(parse(&reply[..used])),
            Ok(n) => used += n,
            Err(e) if e.kind() == WouldBlock => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

#[cfg(unix)]
pub(super) async fn resolve(socket: &Path, ticket: &[u8; 32]) -> Option<Member> {
    // This deadline is nested inside the relay's handshake timeout and quota.
    super::timeout(super::Duration::from_millis(500), exchange(socket, ticket))
        .await
        .ok()?
        .ok()?
}

#[cfg(not(unix))]
pub(super) async fn resolve(_: &Path, _: &[u8; 32]) -> Option<Member> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::parse;
    use crate::relay::{
        DIRECTORY, Guests, PROTOCOL, Rate, Room, Scope, Shared, authenticate, directory,
    };
    use std::{path::Path, time::Duration};
    use tokio::{net::UnixListener, time::timeout};

    const VALID: &[u8] = b"abcde0123456 Blue_Rider-abcde\n";

    #[test]
    fn requires_one_safe_name_bound_to_a_lowercase_handle() {
        assert_eq!(parse(VALID).unwrap().name, "Blue_Rider-abcde");
        for line in [
            "",
            "abcde012345 Blue-abcde\n",
            "abcde01234567 Blue-abcde\n",
            "abcde012345F Blue-abcde\n",
            "abcde012345g Blue-abcde\n",
            "abcde0123456 Blue-abcdf\n",
            "abcde0123456 Blue-ABCDE\n",
            "abcde0123456 Blueabcde\n",
            "abcde0123456 Blue-Rider2-abcde\n",
            "abcde0123456 gUeSt2-abcde\n",
            "abcde0123456 Blüe-abcde\n",
            "abcde0123456  Blue-abcde\n",
            "abcde0123456 Blue-abcde",
            "abcde0123456 Blue-abcde\r\n",
            "abcde0123456 Blue-abcde\n\n",
        ] {
            assert!(parse(line.as_bytes()).is_none());
        }
    }

    #[test]
    fn anonymous_roster_labels_only_go_to_participating_seats() {
        let marked = parse(b"abcde0123456 Blue-abcde 0123456789abcdef0123456789abcdef\n").unwrap();
        let old = parse(VALID).unwrap();
        let guest = super::Member::named("Guest123".into());
        assert!(marked.label_for(&guest, 1).is_none());
        assert!(guest.label_for(&marked, 1).is_none());
        assert!(marked.label_for(&old, 1).is_none());
        assert!(old.label_for(&marked, 1).is_none());
        let notice = marked.label_for(&marked, 3).unwrap();
        assert_eq!(notice.0, super::super::ACTIVITY);
        assert_eq!(notice.1, 3);
        assert_eq!(notice.2, "seat 0123456789abcdef0123456789abcdef");
        assert!(super::super::Activity::decode(&notice.2).is_none());
        assert!(parse(b"abcde0123456 Blue-abcde bad\n").is_none());
    }

    #[test]
    fn linked_moderation_survives_renames_and_reserves_static_names() {
        let mut room = Room {
            capacity: 2,
            ..Room::default()
        };
        let original = parse(VALID).unwrap();
        let renamed = parse(b"abcde0123456 Red-abcde\n").unwrap();
        let collision = parse(b"abcdefffffff blue_rider-abcde\n").unwrap();
        assert!(original.identity == renamed.identity);
        assert!(room.reserve(&original).unwrap().is_some());
        assert!(room.reserve(&collision).is_err());
        room.admin("mute", &original.name);
        assert!(room.reserve(&renamed).unwrap().is_some());
        assert!(room.muted.contains(&renamed.identity));
        room.admin("unmute", &renamed.name);
        assert!(room.muted.is_empty());
        room.admin("ban", &renamed.name);
        assert!(room.reserve(&original).is_err());
        room.invites.push(([1; 32], original.name.clone()));
        room.admin("ban", &original.name);
        assert!(room.reserve(&collision).is_err());
    }

    #[tokio::test]
    async fn only_unknown_private_tickets_reach_the_enabled_socket() {
        let path = std::env::temp_dir().join(format!("wsr6-{:x}.sock", getrandom::u64().unwrap()));
        let listener = UnixListener::bind(&path).unwrap();
        let room = Shared::default();
        {
            let mut r = room.lock().unwrap();
            assert!(r.set_linked_socket(Scope::Internet, &path).is_err());
            r.directory = true;
            r.capacity = 2;
            r.invites.push(([1; 32], "Gold".into()));
            assert!(r.set_linked_socket(Scope::Lan, &path).is_err());
            assert!(r.set_linked_socket(Scope::Local, &path).is_err());
            assert!(
                r.set_linked_socket(Scope::Internet, Path::new("relative"))
                    .is_err()
            );
        }
        assert!(authenticate(&room, DIRECTORY, [3; 32]).await.is_err());
        room.lock()
            .unwrap()
            .set_linked_socket(Scope::Internet, &path)
            .unwrap();
        assert!(authenticate(&room, PROTOCOL, [3; 32]).await.is_err());
        assert!(
            authenticate(&room, directory::GUEST, [2; 32])
                .await
                .is_err()
        );
        room.lock().unwrap().guests = Some(Guests {
            prefix: "Guest123456-".into(),
            shown: Default::default(),
            keys: Default::default(),
            joins: Rate::new(2., 32.),
        });
        let guest = authenticate(&room, directory::GUEST, [2; 32])
            .await
            .unwrap();
        assert!(guest.name.starts_with("Guest"));
        assert!(authenticate(&room, DIRECTORY, [2; 32]).await.is_err());
        let invited = authenticate(&room, DIRECTORY, [1; 32]).await.unwrap();
        assert_eq!(invited.name, "Gold");
        room.lock().unwrap().admin("ban", "Gold");
        let removed = authenticate(&room, DIRECTORY, [1; 32]).await.unwrap();
        assert!(room.lock().unwrap().reserve(&removed).is_err());

        let inbox = async {
            let (stream, _) = listener.accept().await.unwrap();
            // Readiness can be spurious even on a local stream.
            let mut request = [0; 32];
            let mut used = 0;
            while used < request.len() {
                stream.readable().await.unwrap();
                match stream.try_read(&mut request[used..]) {
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                    Ok(0) => panic!("short ticket"),
                    n => used += n.unwrap(),
                }
            }
            assert_eq!(&request, &[3; 32]);
            assert!(room.try_lock().is_ok());
            for mut part in VALID.chunks(10) {
                while !part.is_empty() {
                    stream.writable().await.unwrap();
                    match stream.try_write(part) {
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                        Ok(0) => panic!("short reply"),
                        n => part = &part[n.unwrap()..],
                    }
                }
                tokio::task::yield_now().await;
            }
        };
        let (linked, served) = tokio::join!(
            authenticate(&room, DIRECTORY, [3; 32]),
            timeout(Duration::from_secs(2), inbox)
        );
        served.unwrap();
        assert_eq!(linked.unwrap().name, "Blue_Rider-abcde");
        std::fs::remove_file(path).unwrap();
        assert!(authenticate(&room, DIRECTORY, [3; 32]).await.is_err());
    }
}
