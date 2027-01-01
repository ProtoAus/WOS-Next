#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Run a real directory restart through the desktop Room::frame state machine.
set -euo pipefail
umask 077
cd "$(dirname -- "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
export SURF_RESTART_KEYS="$work/keys"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export SURF_RESTART_RELAY="$CARGO_TARGET_DIR/debug/room-relay"
cargo build --locked --offline --features relay --bin room-relay
unshare -Urn bash -ec '
    ip link set lo up
    python3 -B tools/invitations.py "$SURF_RESTART_KEYS" Blue Gold
    exec cargo test --locked --offline --manifest-path desktop/Cargo.toml \
        --bin wosnext-rooms -- social::tests::recover_directory_then_respect_leave --exact --ignored
'
