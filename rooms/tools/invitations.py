# SPDX-License-Identifier: GPL-2.0-or-later
"""Local/LAN invitations (1 day) or Internet directory profiles (30 days). Store outside the checkout."""
from argparse import ArgumentParser
from ipaddress import IPv4Address, IPv4Network, IPv6Network, ip_address
import os
from pathlib import Path
import re
import secrets
import subprocess
import tempfile


def public_unicast(addr):
    # Match Scope::Internet even on Python versions with older is_global tables.
    if addr.version == 4:
        return not any(addr in IPv4Network(net) for net in (
            '0.0.0.0/8', '10.0.0.0/8', '100.64.0.0/10', '127.0.0.0/8', '169.254.0.0/16',
            '172.16.0.0/12', '192.0.0.0/24', '192.0.2.0/24', '192.88.99.0/24',
            '192.168.0.0/16', '198.18.0.0/15', '198.51.100.0/24', '203.0.113.0/24',
            '224.0.0.0/3'))
    return addr in IPv6Network('2000::/3') and not any(addr in IPv6Network(net) for net in (
        '2001::/23', '2001:db8::/32', '2002::/16', '3fff::/20'))


def write_private(path, data):
    # Inherited default ACLs can override umask. Restrict the creation mode too.
    with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), 'wb') as out:
        out.write(data)


def issue(root, names, port, lan=None, *, internet=None, guests=False):
    if guests and (internet is None or any(n.lower().startswith('guest') for n in names)):
        raise ValueError('--guests requires --internet; the Guest prefix is reserved')
    host, san = '127.0.0.1', 'DNS:localhost'
    if internet is not None:
        addr = ip_address(internet)
        if lan is not None or '%' in internet or not public_unicast(addr):
            raise ValueError('use only the relay host’s public unicast IP address')
        host = f'[{addr}]' if addr.version == 6 else str(addr)
        san = f'IP:{addr}'
    elif lan is not None:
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
    server.mkdir(mode=0o700)
    (server / 'members').mkdir(mode=0o700)
    (root / 'players').mkdir(mode=0o700)
    with tempfile.TemporaryDirectory(dir=root) as work:
        pem = Path(work) / 'key.pem'
        days = '30' if internet is not None else '1'
        subprocess.run(['openssl', 'req', '-x509', '-nodes', '-days', days, '-newkey', 'ec',
                        '-pkeyopt', 'ec_paramgen_curve:P-256', '-subj', '/CN=practice-room',
                        '-addext', f'subjectAltName={san}', '-addext', 'basicConstraints=critical,CA:FALSE',
                        '-addext', 'extendedKeyUsage=serverAuth', '-keyout', pem,
                        '-outform', 'DER', '-out', server/'server.der'], check=True)
        subprocess.run(['openssl', 'pkcs8', '-topk8', '-nocrypt', '-in', pem, '-outform', 'DER',
                        '-out', server/'key.der'], check=True)
    (server/'server.der').chmod(0o600)
    (server/'key.der').chmod(0o600)
    address = f'{host}:{port}\n'.encode('ascii')
    if internet is not None:
        write_private(server/'address', address)
    cert = (server/'server.der').read_bytes()
    if guests:
        public = root / 'public'
        public.mkdir(mode=0o700)
        write_private(public/'guest', b'WSR6/visitor/map-browser!')
        write_private(public/'address', address)
        write_private(public/'server.der', cert)
    for name in names:
        dst = root / 'players' / name
        dst.mkdir(mode=0o700)
        key = secrets.token_bytes(32)
        write_private(server/'members'/name, key)
        write_private(dst/'ticket', key)
        write_private(dst/'server.der', cert)
        write_private(dst/'address', address)


if __name__ == '__main__':
    p = ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument('root', type=Path)
    p.add_argument('names', nargs='+')
    p.add_argument('--port', type=int, default=44033)
    scope = p.add_mutually_exclusive_group()
    scope.add_argument('--lan', metavar='IP', help='use a private IPv4 address instead of loopback')
    scope.add_argument('--internet', metavar='IP', help='provision a directory at a public IPv4 or IPv6 address')
    p.add_argument('--guests', action='store_true', help='also generate a public profile without an invitation')
    a = p.parse_args()
    try:
        issue(a.root, a.names, a.port, a.lan, internet=a.internet, guests=a.guests)
    except (ValueError, OSError) as error:
        p.error(str(error))
