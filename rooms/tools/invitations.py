# SPDX-License-Identifier: GPL-2.0-or-later
"""One-day local or private LAN invitations. Store outside the checkout."""
from argparse import ArgumentParser
from ipaddress import IPv4Address, IPv4Network
import os
from pathlib import Path
import re
import secrets
import subprocess
import tempfile


def issue(root, names, port, lan=None):
    host, san = '127.0.0.1', 'DNS:localhost'
    if lan is not None:
        addr = IPv4Address(lan)
        if not any(addr in IPv4Network(net) for net in ('10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16')):
            raise ValueError('use the relay host’s private IPv4 address')
        host, san = str(addr), f'IP:{addr}'
    if not 1 <= port <= 65535 or not (1 <= len(names) <= 32):
        raise ValueError('invalid port or invitation count')
    if len({name.lower() for name in names}) != len(names) or not all(
            re.fullmatch('[A-Za-z0-9_-]{1,16}', name) for name in names):
        raise ValueError('names must be distinct and have 1-16 ASCII letters, numbers, _ or -')
    os.umask(0o077)
    root.mkdir(mode=0o700)
    server = root / 'relay'
    (server / 'members').mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=root) as work:
        pem = Path(work) / 'key.pem'
        subprocess.run(['openssl', 'req', '-x509', '-nodes', '-days', '1', '-newkey', 'ec',
                        '-pkeyopt', 'ec_paramgen_curve:P-256', '-subj', '/CN=practice-room',
                        '-addext', f'subjectAltName={san}', '-addext', 'basicConstraints=critical,CA:FALSE',
                        '-addext', 'extendedKeyUsage=serverAuth', '-keyout', pem,
                        '-outform', 'DER', '-out', server/'server.der'], check=True)
        subprocess.run(['openssl', 'pkcs8', '-topk8', '-nocrypt', '-in', pem, '-outform', 'DER',
                        '-out', server/'key.der'], check=True)
    for name in names:
        dst = root / 'players' / name
        dst.mkdir(parents=True)
        key = secrets.token_bytes(32)
        (server/'members'/name).write_bytes(key)
        (dst/'ticket').write_bytes(key)
        (dst/'server.der').write_bytes((server/'server.der').read_bytes())
        (dst/'address').write_text(f'{host}:{port}\n')


if __name__ == '__main__':
    p = ArgumentParser(description=__doc__)
    p.add_argument('root', type=Path)
    p.add_argument('names', nargs='+')
    p.add_argument('--port', type=int, default=44033)
    p.add_argument('--lan', metavar='IP', help='use a private IPv4 address instead of loopback')
    a = p.parse_args()
    try:
        issue(a.root, a.names, a.port, a.lan)
    except (ValueError, OSError) as error:
        p.error(str(error))
