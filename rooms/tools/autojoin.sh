#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Real desktop and relay. No display or real network interfaces.
set -euo pipefail
umask 077
cd "$(dirname -- "$0")/../.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/rooms/target}"
cargo build --locked --offline --manifest-path rooms/Cargo.toml --features relay --bin room-relay
cargo build --locked --offline --manifest-path rooms/desktop/Cargo.toml --bin wosnext-rooms
unset WOS_ONLINE
unshare -Urn bash -ec '
    ip link set lo up
    ip addr add 172.32.0.1/32 dev lo
    exec python3 -B rooms/tools/autojoin.py
'
