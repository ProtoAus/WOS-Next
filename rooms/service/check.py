# SPDX-License-Identifier: GPL-2.0-or-later
"""Check the Internet certificate before startup and optionally audit a guest bundle."""
from argparse import ArgumentParser
from ipaddress import IPv4Address, IPv4Network, ip_address
import os
from pathlib import Path
import re
import ssl
import subprocess
import tempfile


def read(path, limit):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > limit:
        raise ValueError(f'expected a bounded regular file: {path}')
    return path.read_bytes()


def check(server, profile):
    guests = os.environ.get('WOS_GUESTS', '')
    if guests not in ('', '--guests'):
        raise ValueError('WOS_GUESTS must be empty or --guests')
    if not re.fullmatch('[0-9a-fA-F]{16}', os.environ.get('WOS_REVISION', '')):
        raise ValueError('set WOS_REVISION to the exact --room-version value')
    bind = os.environ.get('WOS_BIND', '')
    host, _, port = bind.rpartition(':')
    if '%' in host or not re.fullmatch('[0-9]{1,5}', port) or not 1024 <= int(port) <= 65535:
        raise ValueError('set WOS_BIND to a public IP and an unprivileged UDP port')
    ip = ip_address(host.strip('[]'))
    canonical = f'[{ip}]' if ip.version == 6 else str(ip)
    if not ip.is_global or ip.is_multicast or bind != f'{canonical}:{int(port)}':
        raise ValueError('use the provisioned numeric public address and port')
    local = os.environ.get('WOS_LOCAL_IPV4', '')
    if local:
        # is_private also accepts loopback and documentation ranges in Python.
        lan = IPv4Address(local)
        if ip.version != 4 or not any(lan in IPv4Network(net) for net in (
                '10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16')):
            raise ValueError('WOS_LOCAL_IPV4 requires RFC 1918 and a public IPv4 endpoint')
    address = read(server / 'address', 64)
    if address != f'{bind}\n'.encode('ascii'):
        raise ValueError('WOS_BIND differs from the provisioned address')

    # Verify the self-signed pin, validity dates, IP SAN and server purpose.
    # Reject trailing bytes too: only a single certificate may be distributed.
    der = read(server / 'server.der', 8192)
    pem = subprocess.run(['openssl', 'x509', '-inform', 'DER'], input=der,
                         stdout=subprocess.PIPE, check=True).stdout
    if ssl.PEM_cert_to_DER_cert(pem.decode('ascii')) != der:
        raise ValueError('expected a single DER certificate')
    with tempfile.NamedTemporaryFile() as pin:
        pin.write(pem)
        pin.flush()
        subprocess.run(['openssl', 'verify', '-trusted', pin.name, '-check_ss_sig',
                        '-purpose', 'sslserver', '-verify_ip', str(ip), pin.name],
                       stdout=subprocess.DEVNULL, check=True)
    if profile is not None:
        if not guests or profile.is_symlink() or not profile.is_dir():
            raise ValueError('guest profile requires explicit --guests and a real directory')
        expected = {'address': address, 'server.der': der, 'guest': b'WSR6/visitor/map-browser!'}
        if {p.name for p in profile.iterdir()} != expected.keys() or any(
                read(profile / name, len(data)) != data for name, data in expected.items()):
            raise ValueError('guest profile must contain only the matching address, server.der and guest')


if __name__ == '__main__':
    parser = ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('server', type=Path)
    parser.add_argument('--guest-profile', type=Path)
    args = parser.parse_args()
    try:
        check(args.server, args.guest_profile)
    except (ValueError, OSError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
