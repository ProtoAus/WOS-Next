#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Opt-in directory link benchmark. Same Linux prerequisites as test.sh.
set -euo pipefail
umask 077
cd "$(dirname -- "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export SURF_QUALITY_KEYS="$work/room"
unshare -Urn bash -ec '
    ip link set lo up
    python3 -B tools/invitations.py "$SURF_QUALITY_KEYS" near far
    exec cargo test -j1 --release --offline --locked --features relay --test quality -- --ignored --nocapture
'
