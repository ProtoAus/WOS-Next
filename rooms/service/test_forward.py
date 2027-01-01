# SPDX-License-Identifier: GPL-2.0-or-later
"""Exercise the service behind a synthetic IPv4 port forward, on isolated lo only."""
import os
from pathlib import Path
import selectors
import socket
import subprocess
import sys
import time
from contextlib import ExitStack


def main():
    devices = Path('/proc/net/dev').read_text().splitlines()[2:]
    if [line.split(':')[0].strip() for line in devices] != ['lo']:
        raise SystemExit('isolated loopback required')
    public = ('172.32.0.1', 47123)
    private = ('192.168.88.10', 47123)
    if os.environ['WOS_BIND'] != '172.32.0.1:47123' or os.environ['WOS_LOCAL_IPV4'] != private[0]:
        raise SystemExit('use test.sh synthetic endpoints')
    with ExitStack() as stack:
        events = stack.enter_context(selectors.DefaultSelector())
        front = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
        # This bind also prevents the relay from accidentally using the public socket.
        front.bind(public)
        events.register(front, selectors.EVENT_READ)
        flows = {}
        deadline = time.monotonic() + 45
        with subprocess.Popen(sys.argv[1:]) as task:
            try:
                while task.poll() is None:
                    if time.monotonic() > deadline:
                        raise TimeoutError('forwarding fixture timed out')
                    for key, _ in events.select(0.05):
                        data, source = key.fileobj.recvfrom(65535)
                        if key.fileobj is front:
                            if source not in flows:
                                peer = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
                                peer.bind((public[0], 0))
                                events.register(peer, selectors.EVENT_READ, source)
                                flows[source] = peer
                            flows[source].sendto(data, private)
                        elif source == private:
                            front.sendto(data, key.data)
            finally:
                if task.poll() is None:
                    task.kill()
            if task.returncode or not flows:
                raise SystemExit('no successful forwarded session')


if __name__ == '__main__':
    main()
