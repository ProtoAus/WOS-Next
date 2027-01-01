# Run one WSR6 Internet directory under systemd

This is an operator package, not a running endpoint. It uses the existing
[Internet directory](../README.md#internet-directory) with **invitations only**
unless the operator explicitly enables guests. No maps, GPU, account service,
DNS lookup or shared game install. A service restart disconnects everyone;
guests, bans and room state don't persist. There is no console in service mode.

Use an approved dedicated Linux host with systemd, Python 3, OpenSSL 3+, a
synchronized clock, UDP abuse protection and a stable public unicast IPv4 or
IPv6 address. By default the address must be assigned directly to the host.
Pick one unused UDP port 1024–65535. Keep inbound traffic closed until tested,
then allow only that port and the intended audience. Never expose the LAN mode
or bind a wildcard.

### Optional linked seats (Linux, same host)

For an Internet directory with a trusted local account service, set the service environment `WOS_LINKED_SOCKET=/run/wos-linked.sock` via a systemd drop-in **only after** configuring a matching resolver. Do not add fields to `relay.conf`. Keep the socket under a trusted, non-writable parent with access limited to the account service and relay group. Do not give the relay access to the private database. There is no public lookup endpoint. Leave this variable unset to disable it.

Only an unknown private WSR6 ticket is sent to the Unix stream (32 bytes). A successful resolver returns one ASCII line `HANDLE NAME` then EOF, within 500 ms. A participating resolver may append a space and a random 32-character lowercase hex seat label before the newline. Upgrade the relay before enabling this option. The relay shares the disposable label only between participating linked seats, never the ticket or full handle. Do not derive labels from permanent IDs or credentials. The handle is 12 lowercase hex digits. The display name must be valid, outside the Guest namespace and end in `-` plus the first five handle digits. The relay reserves case-insensitive names and moderates by handle; renaming or rotating a ticket does not clear an active ban. The linked registry admits up to 4096 identities between restarts. A missing resolver cannot admit an unknown private ticket. Existing private invitations and explicit `--guests` access work independently. Changing this configuration requires an approved restart; preserve the current certificate, guest profile, course revision and member files.

### IPv4 behind a router (optional, Linux service only)

Keep `IP` and `WOS_BIND` public. For a server behind destination NAT, reserve
one stable RFC 1918 IPv4 address on that host. Set `WOS_LOCAL_IPV4` to that
address **without a port** before provisioning below. Forward the same single
UDP port from the public address to the local address. No client changes;
the server's local socket changes, not its identity, guest policy or profile.
Leave the variable empty for a direct public bind.

The forward must preserve public client source addresses. The relay still
rejects LAN sources, so testing from the same LAN via NAT hairpin may fail.
Verify from a separate Internet connection. If the ISP uses carrier-grade NAT
and will not provide an inbound mapping, use a directly reachable host instead.
Do not substitute the private address in profiles or certificates.

## Build and provision

From a reviewed matching checkout, with locked dependencies cached:

```bash
bash rooms/service/test.sh  # needs unshare -Urnm, ip, mount and systemd-analyze
cargo build --offline --locked --release --manifest-path rooms/Cargo.toml \
    --features relay --bin room-relay --target-dir rooms/target
```

The test runs on isolated loopback, including a read-only members bind mount,
real QUIC clients, opt-in guests, shutdown and restart. It verifies the unit
with the local binary path; it does not start systemd services.

On the approved host, use Bash. Set `IP`, `PORT`, `WOS_REVISION` (exact
16-digit output of the **matching rooms desktop** `--room-version`, not Git)
and `ROOT` (new absolute directory on private storage **outside** the checkout).
Replace the two example names with intended invitation names. Retain at least
one private member, even on a guest-enabled directory. Use fresh material per
service; do not use production files in tests.

```bash
set -euo pipefail
umask 077
: "${IP:?}" "${PORT:?}" "${WOS_REVISION:?}" "${ROOT:?}"
access=()
# access=(--guests)  # uncomment ONLY for open guest access
python3 -IB rooms/tools/invitations.py --internet "$IP" --port "$PORT" \
    "${access[@]}" "$ROOT" Blue Gold
WOS_BIND=$(<"$ROOT/relay/address")   # IPv6 uses [IP]:PORT
WOS_GUESTS=${access[0]-}
export WOS_BIND WOS_REVISION WOS_GUESTS WOS_LOCAL_IPV4="${WOS_LOCAL_IPV4:-}"
python3 -IB rooms/service/check.py "$ROOT/relay"
printf 'WOS_BIND=%s\nWOS_REVISION=%s\nWOS_GUESTS=%s\nWOS_LOCAL_IPV4=%s\n' \
    "$WOS_BIND" "$WOS_REVISION" "$WOS_GUESTS" "$WOS_LOCAL_IPV4" > "$ROOT/relay.conf"
```

`relay.conf` contains **no secrets**. The preflight checks the numeric endpoint,
revision syntax, guest flag, certificate validity and IP. The relay additionally
checks scope, key, invitation files and the actual UDP bind before notifying
systemd. An incompatible but well-formed revision is caught by a client test.

## First install (operator only)

Have the administrator create a dedicated unprivileged non-login system user
and group `wos-relay`, with no other memberships or jobs. Check that all paths
below are unused. With the same Bash variables and a trusted host-native build:

```bash
base=/etc/wos-relay
sudo mkdir -m 0750 "$base"  # fails if already provisioned
sudo chgrp wos-relay "$base"
sudo install -d -o root -g wos-relay -m 0750 "$base/relay" "$base/relay/members" "$base/members"
sudo install -o root -g root -m 0600 "$ROOT/relay.conf" "$base/relay.conf"
sudo install -o wos-relay -g wos-relay -m 0400 "$ROOT/relay/"{address,server.der,key.der} "$base/relay/"
sudo install -o wos-relay -g wos-relay -m 0400 "$ROOT/relay/members/"* "$base/members/"
sudo install -D -m 0755 rooms/target/release/room-relay /usr/local/libexec/wos-room-relay
sudo install -D -m 0644 rooms/service/check.py /usr/local/libexec/wos-relay-check.py
sudo install -m 0644 rooms/service/wos-room-relay.service /etc/systemd/system/
sudo systemd-analyze verify /etc/systemd/system/wos-room-relay.service
sudo systemctl daemon-reload
sudo systemctl start wos-room-relay
sudo systemctl status --no-pager wos-room-relay
sudo journalctl -u wos-room-relay -n 20 --no-pager
```

The manager mounts `/etc/wos-relay/members` read-only over the **empty**
`relay/members` at startup. Only a trusted external operator should manage
that source. Keep member files readable only by `wos-relay`; no symlinks,
backups or staging files inside it. For a roster change, prepare a complete
replacement separately, stop, swap the directory and start. Don't rely on
in-place changes or a reload to revoke an active connection.

## Verify, deliver, enable

Look for `room ready` with the actual bind address (`WOS_LOCAL_IPV4` when
forwarding), revision and guest setting.
Allow just a test client through the firewall first. On that client use
`WOS_ONLINE=/absolute/profile ./wosnext --check-online` with a matching desktop.
This briefly joins a real seat. Test a controlled restart and reconnect before
`sudo systemctl enable wos-room-relay` and widening the UDP rule as approved.
A failed process retries after 15 seconds; stop the unit to suspend retries.
`systemctl stop` sends SIGTERM and allows bounded QUIC close before exit.

- Private: transfer **only** `players/NAME/` securely to that individual. Keep
  the ticket 0600. Never distribute `ROOT`, `relay/`, `members/` or `key.der`.
- Guests: first run `python3 -IB rooms/service/check.py "$ROOT/relay" --guest-profile "$ROOT/public"`
  with the exported settings above. Deliver only `address`, `guest` and
  `server.der` from that validated folder over an authenticated channel. This
  pins the relay, not a player. Supply it as `online/` beside the rooms binary
  or use `./wosnext --set-online /absolute/profile`. Never overlay a private
  profile. Anyone with the guest profile can join; there are no reserved seats.

## Renewal and rollback

Monitor journal failures, reachability, the 32-seat limit and the 4096 fresh
sessions per process guest cap. Alert daily on a nonzero result from
`sudo openssl x509 -inform DER -in /etc/wos-relay/relay/server.der -checkend 604800 -noout`.
Certificates last **30 days**. Well before expiry, or after an endpoint or key
change, prepare a fresh generation and matching profiles. Schedule a cutover,
stop, replace the configuration and pins together, start and test again.
Coordinate the current member roster with its owner; never silently restore
revoked tickets. Deliver new pins securely. Old pins do not follow a renewal.

Before any change, save a protected known-good copy of the binary, check,
unit, configuration and matching profiles. On failure, close ingress, stop,
restore a still-valid, uncompromised set with correct modes and current
revocations, daemon-reload, start and retest before reopening. If no safe
previous set exists, `sudo systemctl disable --now wos-room-relay`, keep the
port closed and withdraw the bad profile. Reissue compromised material rather
than rolling it back.
