# Multiplayer rooms (experimental, Linux)

For **same-map lobbies**, direct online launches, switching maps, or private LAN play with up to 32 riders, follow the [multiplayer browser instructions](../MENU.md#play-with-other-people). The quickest test is `bash rooms/play.sh duo`: two real game windows, no bot. Use Y for map chat and F6 in the browser after a disconnect. `check-lobbies` tests a directory invitation, not an original single-map room.

## Classic single-map Anubis practice rooms

The following commands describe **classic rooms**, which keep their own protocol and offline fallback.

Surf together, see animated riders and chat. Each player runs the map and
physics locally. The relay only knows about the room: it cannot change a
player's movement, teleport someone, finish a run or submit a time. A lost
connection leaves you practising offline. This isn't competitive play.

Use the **same source revision** on the computers. Each desktop needs the
[normal build tools](../README.md) and its own trusted `surf_anubis.bsp` and
practice files. No map or game content is transferred. The optional build
also uses crates.io dependencies pinned by `rooms/Cargo.lock`. The host needs
Python 3 and OpenSSL. Run the commands below from the repository root.

## Try it alone

```sh
bash rooms/play.sh demo
```

This starts a loopback-only relay on UDP 44033, a moving test peer named
Echo and the practice game with factory settings. Open the console (backtick)
and type `say hello`. Echo replies. Closing the game stops the demo and
removes the temporary invitations.

## Play on two computers

Use only on a trusted private network with clocks set correctly. Do not
forward ports to the internet. The host must have an actual private IPv4
address in `10/8`, `172.16/12` or `192.168/16`. Wildcards, DNS names and
public addresses aren't accepted. A private address is **not** proof of a
trusted network: use host firewall rules to restrict UDP 44033 to the
intended peers. Nothing here changes network or firewall settings.

1. On the host, substitute its LAN address below. Use a **new directory
   outside the checkout**. This starts the relay in the foreground and
   makes one invitation for each named player (2–32). Wait for `room ready`.

   ```sh
   bash rooms/play.sh host 192.168.1.20 "$HOME/surf-evening" Blue Gold
   ```

2. Keep `relay/` private. Securely transfer **only** `players/Gold/` to
   Gold's computer. The three files are `address`, `server.der` and a secret
   `ticket`. Preserve permissions (`chmod 700 Gold; chmod 600 Gold/ticket`
   if necessary). Don't paste a ticket into the console or share a folder
   between players. Only open invitations from a trusted host.

3. In a second terminal on the host and on Gold's computer respectively:

   ```sh
   bash rooms/play.sh join "$HOME/surf-evening/players/Blue"
   bash rooms/play.sh join "$HOME/Gold"
   ```

   Both should see two players in the room. Move away from the shared start
   so the other figure is visible. Try `say hello` in each direction.

4. In the relay terminal type `quit` when finished. Remove the disposable
   folders after use. The generated server certificate lasts one day; restart
   with a new directory and fresh invitations for the next session. Expiry
   stops new connections; **stop the relay** to end existing connections.

To test the connection **before launching the game**, run
`bash rooms/play.sh check "$HOME/Gold"`. This briefly joins and leaves the
room as Gold (visible to others), without opening a window, loading a map,
sending movement or chatting. Don't use the same invitation in a running
game at the same time.

If offline, check that the host is running, the invitation matches the bound
address and current certificate, the ticket isn't in use, and the peers can
reach one another over UDP. Check the course ID on both desktops using
`target/release/wosnext-rooms --room-version`. Then type `join` in the game.
There is no automatic reconnect, public discovery or TCP fallback.

## Controls and privacy

- Press **Y** for chat (if unbound), Enter to send, Esc to cancel. Or in the invited game console type `say hello`, `mute Gold`, `unmute Gold`,
  `leave` or `join`. Chat accepts 1–96 printable ASCII bytes. These commands
  are for keyboard input, not config files or binds. Chat isn't executed,
  added to console history or written to the game log. A successful map
  change ends the invitation. Launch again to reconnect.
- While connected, the relay and peers see the assigned name, text and
  visual samples (position, facing, ducking, tick and discontinuity markers).
  Noclip, watching and detached cameras suppress poses; hiding the HUD does
  **not** disconnect. Names may be visible through walls. Recordings, saves
  and input commands stay local. Chat is encrypted in transit, **not**
  end-to-end: the host and other players can read or record it.
- The relay operator can type `mute Gold`, `unmute Gold`, `kick Gold`,
  `ban Gold` or `quit`. Names here are case-sensitive. A ban lasts until
  the relay exits. A ticket grants a name, not a verified identity.

## Separate relay or manual build

The transport uses QUIC with a per-room server certificate, one reliable
ordered stream for membership and chat, and 20 Hz visual datagrams. Old
samples can be lost without stalling play. The client interpolates roughly
100 ms behind, snaps across breaks and fades stale figures after 250 ms,
hiding them at 450 ms. All network I/O runs off the simulation thread.

Classic practice (WSR1) uses assigned accent colours. The multi-map browser
(WSR5) also shares the two RGB colours and a bounded cosmetic gear ID from
**Rider** over reliable activity updates, not in pose traffic. Rebuild both lobby clients and the directory
relay together. Neither mode transfers meshes, textures or animation clips.
`rider_model 0` uses compact outlines locally without changing what others see.

```sh
# Desktop: use this target directory for the normal source-tree data paths.
cargo build --manifest-path rooms/desktop/Cargo.toml --target-dir target --locked --release
revision=$(target/release/wosnext-rooms --room-version)

# Relay only: no Vulkan, game files or checker required. Supply the desktop's
# revision value if running on another computer. Default size 8, maximum 32.
cargo build --manifest-path rooms/Cargo.toml --locked --release --features relay --bin room-relay
python3 -B rooms/tools/invitations.py --lan 192.168.1.20 "$HOME/surf-new" Blue Gold
rooms/target/release/room-relay --lan "$HOME/surf-new/relay" 192.168.1.20:44033 "$revision" 8

# Invited desktop:
target/release/wosnext-rooms surf_anubis --practice --lan-room "$HOME/surf-new/players/Blue"
```

For local-only testing omit both `--lan` options (including the IP in the
invitation generator), bind the relay to `127.0.0.1:44033`, and use `--room`
instead of `--lan-room`. An invitation cannot silently enable LAN mode.

## Live run test (Linux)

This separate experiment requires a **live test invitation** from an operator
running a compatible receiver. It is not a room ticket, an account or a
public score. The operator software is not part of this client release.
Only participate if you trust the operator: they receive and can retain your
movement inputs, arrival times and network address. The connection uses mutual
TLS over QUIC. Don't share the invitation or place it in the checkout.

From the repository root, build both components:

```sh
cargo build --release --locked --manifest-path rooms/Cargo.toml --features shadow --bin shadow-player
cargo build --release --locked --manifest-path rooms/desktop/Cargo.toml --target-dir target --features shadow
```

Rebuild the second command after using `rooms/play.sh`, which builds the
ordinary desktop in the same location. Use a private directory (`chmod 700`)
containing `address`, `host.der`, `cert.der` and a private `key.der` (`chmod 600`).
For an invitation on a trusted private IPv4 LAN:

```sh
python3 -B rooms/shadow.py check --lan "$HOME/live-invite"
python3 -B rooms/shadow.py play --lan "$HOME/live-invite" "$HOME/attempt-1.wosc"
```

Omit `--lan` for loopback. `check` confirms admission without starting an
attempt. `play` launches Anubis practice with factory settings and a new local
capture filename. Input sharing starts when the game arms, **before** the
course clock starts. Fly main in one go. A restart or lost link ends this
live attempt, not practice. The local recorder can still save the next
qualifying finish, even if it wasn't received live. After a finish, a sealed
receipt means the operator saved the inputs, not that a replay passed. Ask
the operator for the result. This one-shot mode never retries or reconnects.

### Repeatable invited session

Use **only** with an invitation for a compatible session receiver. `check` and
`play` above are for one-shot invitations. A repeatable session deliberately
shares movement commands for **each** fresh start in Anubis, including while
waiting in the start zone. Normal play and social rooms do not opt you in.

```sh
python3 -B rooms/shadow.py session "$HOME/session-invite" "$HOME/session.wosc"
# Or start on an individual stage:
python3 -B rooms/shadow.py session --stage 2 "$HOME/session-invite" "$HOME/another.wosc"
```

R retries the current route. Type `main` or `stage 1`, `stage 2`, `stage 3` in
the console to change routes. Every eligible reset requests a fresh receipt;
a connection loss leaves local practice running. The interrupted attempt is
never resumed. A sealed finish is pending review, not a score. The local
recorder creates a new file for each qualifying finish (`session.wosc`,
`session-2.wosc`, ...), even if a receipt was lost. Existing files are not
overwritten. Quit to stop sharing. This is not a ranked game or an account.

## Development checks

After fetching locked dependencies, `bash rooms/tools/test.sh` runs the
transport tests in disposable Linux network namespaces (needs `unshare`,
`ip`, Python and OpenSSL). The private-address test uses an alias on an
isolated loopback device; it doesn't measure physical network performance.
`bash rooms/tools/flight.sh` additionally needs the local practice map,
zones and private movement fixtures. It compares a capture with and without
an impaired room, immediate leave/rejoin and relay loss, then checks the main
and three stage captures. Use `ROOM_SIZE=32` for the larger case.

Source experiment only. The normal game and checker don't depend on this
workspace. Don't distribute optional binaries with the default packaging
scripts; see [NOTICE](../NOTICE) for additional licence requirements.
