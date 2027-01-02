#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Convenience launcher from source. Directory and classic invitations stay separate.
set -euo pipefail
umask 077
caller=$PWD
cd "$(dirname -- "$0")/.."
usage() {
    echo 'Usage: rooms/play.sh duo [MAP] | demo | demo-lobbies [--menu-web] | host[-lobbies] PRIVATE_IPV4 NEW_DIRECTORY NAME NAME ... | resume-lobbies PRIVATE_IPV4 EXISTING_DIRECTORY | check[-lobbies] PLAYER_DIRECTORY | join PLAYER_DIRECTORY | join-lobbies PLAYER_DIRECTORY [MAP] [--menu-web]' >&2
    exit 2
}
absolute() {
    [[ -n $1 ]] || usage
    if [[ $1 == /* ]]; then printf '%s\n' "$1"; else printf '%s/%s\n' "$caller" "$1"; fi
}
map=() web=false
case ${1:-} in
    duo) [[ $# == 1 || ($# == 2 && $2 =~ ^[a-zA-Z0-9_][a-zA-Z0-9_-]{0,127}$) ]] || usage ;;
    demo) (( $# == 1 )) || usage ;;
    demo-lobbies) [[ $# == 1 || ($# == 2 && $2 == --menu-web) ]] || usage ;;
    host|host-lobbies) (( $# >= 5 && $# <= 35 )) || usage; root=$(absolute "$3") ;;
    resume-lobbies) (( $# == 3 )) || usage; root=$(absolute "$3") ;;
    check|check-lobbies|join|join-lobbies)
        (( $# >= 2 )) || usage
        if [[ $1 == join-lobbies ]]; then
            count=$#
            if [[ ${!count} == --menu-web && $count -gt 2 ]]; then web=true; count=$((count-1)); fi
            if (( count == 3 )); then
                [[ $3 =~ ^[a-zA-Z0-9_][a-zA-Z0-9_-]{0,127}$ ]] || usage
                map=(--map "$3")
            elif (( count != 2 )); then usage; fi
        elif (( $# != 2 )); then usage; fi
        player=$(absolute "$2")
        for f in address server.der ticket; do
            [[ -f $player/$f && ! -L $player/$f ]] || { echo 'Expected a player invitation directory' >&2; exit 2; }
        done ;;
    *) usage ;;
esac
if [[ ( $1 == duo || $1 == demo || $1 == demo-lobbies || $1 == join || $1 == join-lobbies ) && -z ${WOS_LOCK_GAME_FD:-} ]] && command -v wos-lock >/dev/null; then
    cd "$caller"
    exec wos-lock game -- bash "$0" "$@"
fi
game=target/release/wosnext-rooms
relay=rooms/target/release/room-relay
features=() options=()
if [[ $web == true || ($1 == demo-lobbies && ${2:-} == --menu-web) ]]; then
    features=(--features menu-web)
    options=(--menu-web)
fi
if [[ ${WOS_BOX3D:-1} == 1 ]]; then features+=(--features box3d); fi
cargo build --release --locked --manifest-path rooms/desktop/Cargo.toml --target-dir target "${features[@]}"
if [[ $1 == join-lobbies ]]; then
    exec "$game" --lan-lobby "$player" "${map[@]}" "${options[@]}"
fi
if [[ $1 == check-lobbies ]]; then
    exec "$game" --check-lan-lobby "$player"
fi
if [[ $1 == check ]]; then
    exec "$game" --check-lan-room "$player"
fi
if [[ $1 == join ]]; then
    exec "$game" surf_anubis --practice --lan-room "$player"
fi
cargo build --release --locked --manifest-path rooms/Cargo.toml --target-dir rooms/target --features relay --bins --examples
revision=$("$game" --room-version)
# Source demos should be playable without a second service. Only load the
# exact known BSP; never guess a replacement from the directory catalogue.
if [[ $1 == demo-lobbies || $1 == host-lobbies || $1 == resume-lobbies ]]; then
    if [[ -z ${WOS_ARENA_CHECKER:-} && -z ${WOS_ARENA_MAP:-} && ${WOS_ARENAS:-1} == 1 ]]; then
        maps=maps
        if [[ ! -d $maps ]]; then maps=../WOS-Client/ftesurf/maps; fi
        bsp=$maps/surf_courtyard.bsp
        if [[ -f $bsp && ! -L $bsp && $(stat -c %s -- "$bsp") == 29705616 ]] &&
           [[ $(sha256sum < "$bsp") == '03c085f0aa86f0c211d69cf4ea0cadfa7f42626fae80bb1bd20e848d4e4d1aa2  -' ]]; then
            cargo build --release --locked --target-dir target --no-default-features --features local-checker --bin wos-local-check
            export WOS_ARENA_CHECKER="$PWD/target/release/wos-local-check"
            WOS_ARENA_MAP=$(realpath -- "$bsp")
            export WOS_ARENA_MAP
            echo 'BattleSurf #1 + BombSurf #1: surf_courtyard'
        else
            echo 'Courtyard arenas unavailable: exact surf_courtyard.bsp not installed.' >&2
        fi
    fi
fi
if [[ $1 == duo ]]; then
    exec python3 -B rooms/tools/duo.py "${2:-surf_anubis}"
fi
if [[ $1 == resume-lobbies ]]; then
    echo 'Only resume a trusted, unexpired directory. Session bans and mutes do not survive restart.'
    exec "$relay" --lan --directory "$root/relay" "$2:44033" "$revision" 32
fi
if [[ $1 == host || $1 == host-lobbies ]]; then
    if [[ $1 == host-lobbies ]]; then options=(--directory); fi
    ip=$2
    shift 3
    python3 -B rooms/tools/invitations.py --lan "$ip" -- "$root" "$@"
    echo "Give each player ONLY their own directory under $root/players. Type quit to stop."
    exec "$relay" --lan "${options[@]}" "$root/relay" "$ip:44033" "$revision" "$#"
fi

# Demo relay and simulated rider always use loopback. Only an explicit
# --menu-web permits the desktop to request public records and media.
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
relay_options=()
if [[ $1 == demo-lobbies ]]; then relay_options=(--directory); fi
"$relay" "${relay_options[@]}" "$tmp/demo/relay" 127.0.0.1:44033 "$revision" </dev/null >"$tmp/ready" &
server=$!
# A cold start with two independent collision workers can take several seconds.
for _ in {1..3000}; do
    if grep -q '^room ready ' "$tmp/ready"; then break; fi
    kill -0 "$server" || exit 1
    sleep 0.02
done
grep -q '^room ready ' "$tmp/ready" || { echo 'Relay did not start' >&2; exit 1; }
if [[ $1 == demo-lobbies ]]; then
    # Match paths::root. This simulated rider only exists inside the demo.
    maps=maps
    if [[ ! -d $maps ]]; then maps=../WOS-Client/ftesurf/maps; fi
    bsp=$maps/surf_anubis.bsp
    if [[ -f $bsp && ! -L $bsp && $(stat -c %s -- "$bsp") -le 33554432 ]]; then
        hash=$(sha256sum < "$bsp")
        echo 'Echo is a simulated local demo peer on surf_anubis, stage 1.'
        rooms/target/release/examples/rider "$tmp/demo/players/Echo" "$revision" --demo-lobby "${hash%% *}" &
        peer=$!
    else
        echo 'No local surf_anubis.bsp for the demo peer. Choose a map under Maps.'
    fi
    "$game" --lobby "$tmp/demo/players/rider0" --factory "${options[@]}"
    exit
fi
rooms/target/release/examples/rider "$tmp/demo/players/Echo" "$revision" --stay &
peer=$!
"$game" surf_anubis --practice --room "$tmp/demo/players/rider0" --factory
