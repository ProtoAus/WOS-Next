// SPDX-License-Identifier: GPL-2.0-or-later
//! Player side only. The trusted launcher supplies a private IPC directory
//! and keeps stdin open. No social room identity or connection is reused.
use quinn::{
    Connection, Endpoint, RecvStream, SendStream, TransportConfig,
    crypto::rustls::QuicClientConfig,
    rustls::{
        self, RootCertStore,
        pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    },
};
use std::{
    fs,
    io::Read,
    net::{Ipv4Addr, SocketAddrV4},
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::{net::UnixDatagram, time::timeout};

#[path = "shadow_player/session.rs"]
mod session;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const HELLO: usize = 26;
const MAX_PACKET: usize = 165;
const START: Duration = Duration::from_secs(6);
const WAIT_GAME: Duration = Duration::from_secs(90);

type Cert = CertificateDer<'static>;

fn private(dir: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err("use a private invitation directory (chmod 700)".into());
    }
    Ok(())
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let path = dir.join(name);
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file() || (name == "key.der" && meta.permissions().mode() & 0o077 != 0) {
        return Err("expected regular invitation files and a private key (chmod 600)".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(8193).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() > 8192 {
        return Err("invalid invitation file size".into());
    }
    Ok(bytes)
}

fn address(text: &str, lan: bool) -> Result<SocketAddrV4> {
    let addr = text.trim().parse::<SocketAddrV4>()?;
    let allowed = if lan {
        addr.ip().is_private()
    } else {
        addr.ip().is_loopback()
    };
    if !allowed || addr.port() == 0 {
        return Err("wrong invitation scope".into());
    }
    Ok(addr)
}

fn config(dir: &Path) -> Result<(quinn::ClientConfig, Cert)> {
    let pin = Cert::from(read(dir, "host.der")?);
    let mut roots = RootCertStore::empty();
    roots.add(pin.clone())?;
    let key = PrivatePkcs8KeyDer::from(read(dir, "key.der")?);
    let cert = Cert::from(read(dir, "cert.der")?);
    // Use the provider pinned in the room workspace. It does not offer
    // post-quantum groups. No system roots, session resumption or early data.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let mut tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_client_auth_cert(vec![cert], key.into())?;
    tls.alpn_protocols = vec![b"wos-shadow-main/1".to_vec()];
    tls.resumption = rustls::client::Resumption::disabled();
    let mut config = quinn::ClientConfig::new(Arc::new(QuicClientConfig::try_from(tls)?));
    let mut t = TransportConfig::default();
    t.max_concurrent_bidi_streams(0u32.into())
        .max_concurrent_uni_streams(0u32.into())
        .keep_alive_interval(Some(Duration::from_secs(2)))
        .max_idle_timeout(Some(quinn::VarInt::from_u32(6000).into()))
        .receive_window(4096u32.into())
        .stream_receive_window(4096u32.into())
        .send_window(4096)
        .datagram_receive_buffer_size(Some(8192))
        .datagram_send_buffer_size(2048);
    config.transport_config(Arc::new(t));
    Ok((config, pin))
}

async fn prepare(
    ep: &Endpoint,
    addr: SocketAddrV4,
    pin: Cert,
    probe: bool,
    hello: &[u8],
) -> Result<(Connection, SendStream, RecvStream)> {
    let conn = ep.connect(addr.into(), &addr.ip().to_string())?.await?;
    let chain = conn
        .peer_identity()
        .ok_or("missing identity")?
        .downcast::<Vec<Cert>>()
        .map_err(|_| "invalid peer")?;
    if chain.as_slice() != [pin] {
        return Err("host certificate does not match invitation".into());
    }
    let (mut tx, mut rx) = conn.open_bi().await?;
    tx.write_all(if probe { b"?" } else { b"+" }).await?;
    tx.write_all(hello).await?;
    let mut response = [0; 1];
    rx.read_exact(&mut response).await?;
    if response != *b"P" {
        return Err("no admission".into());
    }
    Ok((conn, tx, rx))
}

fn commands(data: &[u8], token: &[u8]) -> bool {
    (45..=MAX_PACKET).contains(&data.len())
        && (data.len() - 21).is_multiple_of(24)
        && data[0] == b'D'
        && &data[1..17] == token
}

async fn arm(tx: &mut SendStream, rx: &mut RecvStream, hello: &[u8]) -> Result<[u8; 17]> {
    tx.write_all(hello).await?;
    let mut ready = [0; 17];
    rx.read_exact(&mut ready).await?;
    if ready[0] != b'R' {
        return Err("no arm".into());
    }
    Ok(ready)
}

fn acknowledgement(data: &[u8], token: &[u8]) -> bool {
    data.len() == 21 && data[0] == b'A' && &data[1..17] == token
}

fn expected_reply(data: &[u8], token: &[u8]) -> Option<u8> {
    if data.get(1..17)? != token {
        return None;
    }
    match (data[0], data.len()) {
        (b'X', 17) => Some(b'X'),
        (b'F', 25) => Some(b'S'),
        _ => None,
    }
}

async fn confirm(
    mut tx: SendStream,
    mut rx: RecvStream,
    token: &[u8],
    data: &[u8],
) -> Result<Option<Vec<u8>>> {
    let expected = expected_reply(data, token).ok_or("unexpected game message")?;
    tx.write_all(data).await?;
    tx.finish()?;
    let reply = timeout(Duration::from_secs(2), rx.read_to_end(17)).await??;
    if reply.len() != 17 || &reply[1..] != token || reply[0] != expected {
        return Err("no confirmation from receiver".into());
    }
    Ok((expected == b'S').then_some(reply))
}

// Only start, finish and cancellation wait for reliable delivery. A missing
// movement packet does not block a later overlapping batch or the simulation.
async fn stream(
    conn: &Connection,
    mut tx: SendStream,
    mut rx: RecvStream,
    local: UnixDatagram,
    hello: &[u8],
) -> Result<()> {
    let ready = arm(&mut tx, &mut rx, hello).await?;
    local.send(&ready).await?;
    let token = &ready[1..];
    let mut buf = [0; MAX_PACKET + 1];
    loop {
        tokio::select! {
            n=local.recv(&mut buf)=>{
                let data=&buf[..n?];
                if commands(data,token){
                    conn.send_datagram(data.to_vec().into())?;
                    continue;
                }
                if let Some(reply)=confirm(tx, rx, token, data).await? {
                    local.send(&reply).await?;
                }
                return Ok(());
            },
            packet=conn.read_datagram()=>{
                let data=packet?;
                if !acknowledgement(&data,token) {return Err("bad acknowledgement".into())}
                local.send(&data).await?;
            }
        }
    }
}

async fn run() -> Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    let [_, role, scope, dir, run, revision] = args.as_slice() else {
        return Err("use rooms/shadow.py".into());
    };
    let probe = match role.as_str() {
        "check" => true,
        "player" | "session" => false,
        _ => return Err("expected check, player or session".into()),
    };
    let lan = match scope.as_str() {
        "local" => false,
        "lan" => true,
        _ => return Err("expected local or lan".into()),
    };
    if revision.len() != 16 || !revision.bytes().all(|n| n.is_ascii_hexdigit()) {
        return Err("bad course version".into());
    }
    let (dir, run) = (Path::new(dir), Path::new(run));
    private(dir)?;
    private(run)?;
    let addr = address(std::str::from_utf8(&read(dir, "address")?)?, lan)?;
    let (config, pin) = config(dir)?;
    let bind = if lan {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    let mut ep = Endpoint::client((bind, 0).into())?;
    ep.set_default_client_config(config);
    if role == "session" {
        return session::listen(&ep, addr, pin, run, revision).await;
    }
    let hello = format!("WSL1/main/{revision}");
    let (conn, tx, rx) = timeout(START, prepare(&ep, addr, pin, probe, hello.as_bytes())).await??;
    if probe {
        println!("ready");
        return Ok(());
    }
    let local = UnixDatagram::bind(run.join("server"))?;
    println!("ready");
    let mut first = [0; HELLO + 1];
    let (n, peer) = tokio::select! {
        read=timeout(WAIT_GAME,local.recv_from(&mut first))=>read??,
        _=conn.closed()=>return Err("receiver disconnected".into()),
    };
    if &first[..n] != hello.as_bytes() {
        return Err("wrong game version".into());
    }
    local.connect(peer.as_pathname().ok_or("missing game socket")?)?;
    let result = timeout(
        Duration::from_secs(910),
        stream(&conn, tx, rx, local, hello.as_bytes()),
    )
    .await?;
    conn.close(0u32.into(), b"done");
    let _ = timeout(Duration::from_millis(350), ep.wait_idle()).await;
    result
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    // A closed launcher pipe also ends the helper if the launcher crashed.
    std::thread::spawn(|| {
        let _ = std::io::stdin().read(&mut [0]);
        std::process::exit(1);
    });
    if run().await.is_err() {
        eprintln!("Live link closed. Check the invitation, course version and UDP connectivity.");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_is_never_selected_by_the_invitation() {
        for (input, lan) in [("127.0.0.1:44035", false), ("192.168.1.12:44035", true)] {
            assert!(address(input, lan).is_ok());
            assert!(address(input, !lan).is_err());
        }
        for input in [
            "0.0.0.0:42",
            "192.0.2.1:1",
            "127.0.0.1:0",
            "[::1]:2",
            "localhost:2",
        ] {
            assert!(address(input, true).is_err() && address(input, false).is_err());
        }
    }
    #[test]
    fn control_packets_require_the_current_nonce_and_exact_length() {
        let mut data = [7; 26];
        for (tag, reply, size) in [(b'F', b'S', 25), (b'X', b'X', 17), (b'A', 0, 21)] {
            data[0] = tag;
            for n in 0..=data.len() {
                assert_eq!(
                    expected_reply(&data[..n], &[7; 16]),
                    (tag != b'A' && n == size).then_some(reply)
                );
                assert_eq!(
                    acknowledgement(&data[..n], &[7; 16]),
                    tag == b'A' && n == size
                );
                assert_eq!(expected_reply(&data[..n], &[8; 16]), None);
                assert!(!acknowledgement(&data[..n], &[8; 16]));
            }
        }
    }
    #[test]
    fn commands_are_whole_and_bound_to_this_attempt() {
        let mut data = [0; MAX_PACKET + 1];
        data[0] = b'D';
        for n in 0..=data.len() {
            assert_eq!(
                commands(&data[..n], &[0; 16]),
                [45, 69, 93, 117, 141, 165].contains(&n)
            );
            assert!(!commands(&data[..n], &[1; 16]));
        }
    }
}
