#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Disposable synthetic addresses and credentials only. No system manager or host mounts.
set -euo pipefail
cd "$(dirname -- "$0")/../.."
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/rooms/target}
exec unshare -Urnm bash -euo pipefail <<'TEST'
umask 077
ip link set lo up
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cargo test --offline --locked -j2 --manifest-path rooms/Cargo.toml --features relay --test service --no-run
binary="$CARGO_TARGET_DIR/debug/room-relay"
# Validate the actual unit directives without installing the executable.
sed "s|/usr/local/libexec/wos-room-relay |$binary |" rooms/service/wos-room-relay.service > "$work/wos-room-relay.service"
systemd-analyze verify --man=no "$work/wos-room-relay.service"

reject() {
    if timeout 4s "$@" >"$work/output" 2>&1; then
        echo 'unexpected success' >&2
        exit 1
    else
        test "$?" -lt 124
    fi
}
export WOS_REVISION=0123456789abcdef
unset WOS_LOCAL_IPV4
for ip in 172.32.0.1 2600:1234:5555::99; do
    if [[ $ip == *:* ]]; then
        ip -6 addr add "$ip/128" dev lo nodad
    else
        ip addr add "$ip/32" dev lo
    fi
    export SURF_TEST_SERVICE="$work/$ip"
    python3 -IB rooms/tools/invitations.py --internet "$ip" --port 47123 --guests "$SURF_TEST_SERVICE" Blue Gold
    server="$SURF_TEST_SERVICE/relay"
    profile="$SURF_TEST_SERVICE/public"
    export WOS_BIND=$(<"$server/address")
    mv "$server/members" "$SURF_TEST_SERVICE/members"
    mkdir "$server/members"
    mount --bind "$SURF_TEST_SERVICE/members" "$server/members"
    trap 'umount "$server/members"; rm -rf -- "$work"' EXIT
    mount -o remount,bind,ro "$server/members"
    reject touch "$server/members/unwanted"
    check=(python3 -IB rooms/service/check.py "$server")
    unset WOS_GUESTS
    "${check[@]}"
    reject "${check[@]}" --guest-profile "$profile"
    reject env WOS_GUESTS=yes "${check[@]}"
    reject env WOS_REVISION=bad "${check[@]}"
    reject env WOS_BIND=0.0.0.0:47123 "${check[@]}"
    export WOS_GUESTS=--guests
    "${check[@]}" --guest-profile "$profile"
    touch "$profile/ticket"
    reject "${check[@]}" --guest-profile "$profile"
    rm "$profile/ticket"
    printf x >> "$profile/server.der"
    reject "${check[@]}" --guest-profile "$profile"
    cp "$server/server.der" "$profile/server.der"
    cp "$server/address" "$work/address"
    printf '172.32.0.2:47123\n' > "$server/address"
    reject env WOS_BIND=172.32.0.2:47123 "${check[@]}"
    mv "$work/address" "$server/address"
    reject "$binary" --service --directory "$server" "$WOS_BIND" "$WOS_REVISION"
    reject "$binary" --service --internet --directory "$server" "${WOS_BIND%:*}:47124" "$WOS_REVISION"
    test_service=(cargo test --offline --locked -j2 --manifest-path rooms/Cargo.toml --features relay --test service -- --ignored --nocapture)
    "${test_service[@]}"
    service=("$binary" --service --internet --directory "$server" "$WOS_BIND" "$WOS_REVISION")
    for bad in 0.0.0.0 127.0.0.1 169.254.1.1 100.64.0.1 192.0.2.1 172.32.0.1 ::1 192.168.88.10:47123; do
        reject env WOS_LOCAL_IPV4="$bad" "${check[@]}"
        reject env WOS_LOCAL_IPV4="$bad" "${service[@]}"
    done
    export WOS_LOCAL_IPV4=192.168.88.10
    if [[ $ip == *:* ]]; then
        reject "${check[@]}"
        reject "${service[@]}"
    else
        ip addr add "$WOS_LOCAL_IPV4/32" dev lo
        "${check[@]}" --guest-profile "$profile"
        reject "$binary" --service --internet --directory "$server" "$ip:47124" "$WOS_REVISION"
        reject env WOS_LOCAL_IPV4=192.168.88.11 "${service[@]}"
        python3 -IB rooms/service/test_forward.py "${test_service[@]}"
        echo 'Passed: pinned Internet clients via forwarded IPv4 service'
    fi
    unset WOS_LOCAL_IPV4
    umount "$server/members"
    trap 'rm -rf -- "$work"' EXIT
done
TEST
