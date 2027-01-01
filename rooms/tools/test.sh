#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# No game files, display or device required. Test certificates last one day.
set -euo pipefail
umask 077
cd "$(dirname -- "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export SURF_TEST_KEYS="$work/room" SURF_TEST_LAN="$work/lan"
python3 -B tools/invitations.py "$SURF_TEST_KEYS" rider{0..31}
python3 -B tools/invitations.py --lan 192.168.65.1 "$SURF_TEST_LAN" Blue Gold
for ip in 0.0.0.0 127.0.0.1 192.0.2.1 172.32.0.1 ::1; do
    if python3 -B tools/invitations.py --lan "$ip" "$work/invalid" Blue Gold 2>/dev/null; then
        echo "Invalid relay address accepted: $ip" >&2
        exit 1
    fi
    test ! -e "$work/invalid"
done
cargo test --release --offline --locked --all-features --package surf-rooms
unshare -Urn bash -ec '
    ip link set lo up
    ip addr add 192.168.65.1/32 dev lo
    cargo test --release --offline --locked --features relay --test loopback -- --ignored --test-threads=1
    # Synthetic addresses live solely on the isolated loopback device.
    for ip in 172.32.0.1 2600:1234:5555::99; do
        if [[ $ip == *:* ]]; then
            ip -6 addr add "$ip/128" dev lo nodad
        else
            ip addr add "$ip/32" dev lo
        fi
        export SURF_TEST_INTERNET="$SURF_TEST_KEYS-inet-$ip"
        python3 -B tools/invitations.py --internet "$ip" --guests "$SURF_TEST_INTERNET" Blue Gold
        openssl x509 -inform DER -in "$SURF_TEST_INTERNET/public/server.der" -checkend 2505600 -noout
        cargo test --release --offline --locked --features relay --test internet -- --ignored --test-threads=1
    done
'
