// SPDX-License-Identifier: GPL-2.0-or-later
//! Single-datagram transport for Windows providers lacking ECN or packet info.
//! Each game client owns one endpoint and one connection. No UDP segmentation,
//! source address selection, MTU probing or ancillary data in this mode.
use quinn::{
    AsyncUdpSocket, Endpoint, TokioRuntime, UdpPoller,
    udp::{RecvMeta, Transmit},
};
use std::{
    io::{self, IoSliceMut},
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, ready},
};
use tokio::{io::ReadBuf, net::UdpSocket};

pub(super) fn client(addr: SocketAddr) -> io::Result<Endpoint> {
    let socket = std::net::UdpSocket::bind(addr)?;
    socket.set_nonblocking(true)?;
    let socket = Arc::new(Plain(UdpSocket::from_std(socket)?));
    Endpoint::new_with_abstract_socket(Default::default(), None, socket, Arc::new(TokioRuntime))
}

#[derive(Debug)]
struct Plain(UdpSocket);
#[derive(Debug)]
struct Writable(Arc<Plain>);

impl UdpPoller for Writable {
    fn poll_writable(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.0.0.poll_send_ready(cx)
    }
}

impl AsyncUdpSocket for Plain {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(Writable(self))
    }
    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }
    fn try_send(&self, tx: &Transmit<'_>) -> io::Result<()> {
        self.0.try_send_to(tx.contents, tx.destination).map(|_| ())
    }
    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        loop {
            let mut buf = ReadBuf::new(&mut bufs[0]);
            let addr = match ready!(self.0.poll_recv_from(cx, &mut buf)) {
                // A packet larger than the receive buffer is not a QUIC packet
                // we can use. Winsock reports WSAEMSGSIZE instead of truncating.
                Err(e) if e.raw_os_error() == Some(10040) => continue,
                result => result?,
            };
            let len = buf.filled().len();
            if len == 0 {
                continue;
            }
            meta[0] = RecvMeta {
                addr,
                len,
                stride: len,
                ecn: None,
                dst_ip: None,
            };
            return Poll::Ready(Ok(1));
        }
    }
}
