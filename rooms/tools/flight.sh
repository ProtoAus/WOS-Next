#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Build the room-enabled test harness and run it in the same directory as
# the desktop game (cargo test on a sub-manifest would change its cwd).
set -euo pipefail
umask 077
cd "$(dirname -- "$0")/../.."
export CARGO_NET_OFFLINE=true
cargo build --locked --offline --release --no-default-features --features checker --bin wos-check
cargo build --manifest-path rooms/Cargo.toml --locked --offline --release --features relay --bins --examples
ROOM_GAME_TEST=$(cargo test --manifest-path rooms/desktop/Cargo.toml --features checker --locked --offline --release --no-run --message-format=json | python3 -Bc 'import json,sys; print(next(item["executable"] for item in map(json.loads,sys.stdin) if item.get("executable") and item["profile"]["test"]))')
export ROOM_GAME_TEST
if [[ -z ${WOS_LOCK_GAME_FD:-} ]]; then
    exec ./queue.sh unshare -Urn bash -ec 'ip link set lo up; exec python3 -B rooms/tools/flight.py'
fi
exec unshare -Urn bash -ec 'ip link set lo up; exec python3 -B rooms/tools/flight.py'
