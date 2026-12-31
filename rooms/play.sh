#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Convenience launcher from source. Only host and join opt into a private LAN.
set -euo pipefail
umask 077
caller=$PWD
cd "$(dirname -- "$0")/.."
usage() {
    echo 'Usage: rooms/play.sh demo | host PRIVATE_IPV4 NEW_DIRECTORY NAME NAME ... | check PLAYER_DIRECTORY | join PLAYER_DIRECTORY' >&2
    exit 2
}
absolute() {
    [[ -n $1 ]] || usage
    if [[ $1 == /* ]]; then printf '%s\n' "$1"; else printf '%s/%s\n' "$caller" "$1"; fi
}
case ${1:-} in
    demo) (( $# == 1 )) || usage ;;
    host) (( $# >= 5 && $# <= 35 )) || usage; root=$(absolute "$3") ;;
    check|join) (( $# == 2 )) || usage; player=$(absolute "$2");
        for f in address server.der ticket; do
            [[ -f $player/$f && ! -L $player/$f ]] || { echo 'Expected a player invitation directory' >&2; exit 2; }
        done ;;
    *) usage ;;
esac
if [[ ( $1 == demo || $1 == join ) && -z ${WOS_LOCK_GAME_FD:-} ]] && command -v wos-lock >/dev/null; then
    cd "$caller"
    exec wos-lock game -- bash "$0" "$@"
fi
game=target/release/wosnext-rooms
relay=rooms/target/release/room-relay
cargo build --release --locked --manifest-path rooms/desktop/Cargo.toml --target-dir target
if [[ $1 == check ]]; then
    exec "$game" --check-lan-room "$player"
fi
if [[ $1 == join ]]; then
    exec "$game" surf_anubis --practice --lan-room "$player"
fi
cargo build --release --locked --manifest-path rooms/Cargo.toml --target-dir rooms/target --features relay --bins --examples
revision=$("$game" --room-version)
if [[ $1 == host ]]; then
    ip=$2
    shift 3
    python3 -B rooms/tools/invitations.py --lan "$ip" -- "$root" "$@"
    echo "Give each player ONLY their own directory under $root/players. Type quit to stop."
    exec "$relay" --lan "$root/relay" "$ip:44033" "$revision" "$#"
fi

# Standalone demo: bind only to loopback, never send to an external address.
tmp=$(mktemp -d)
server= peer=
cleanup() {
    for pid in "$peer" "$server"; do
        if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || :; wait "$pid" || :; fi
    done
    rm -rf -- "$tmp"
}
trap cleanup EXIT
python3 -B rooms/tools/invitations.py "$tmp/demo" rider0 Echo
"$relay" "$tmp/demo/relay" 127.0.0.1:44033 "$revision" </dev/null >"$tmp/ready" &
server=$!
for _ in {1..100}; do
    if grep -q '^room ready ' "$tmp/ready"; then break; fi
    kill -0 "$server" || exit 1
    sleep 0.02
done
grep -q '^room ready ' "$tmp/ready" || { echo 'Relay did not start' >&2; exit 1; }
rooms/target/release/examples/rider "$tmp/demo/players/Echo" "$revision" --stay &
peer=$!
"$game" surf_anubis --practice --room "$tmp/demo/players/rider0" --factory
