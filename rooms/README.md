# Multiplayer rooms (experimental, Linux)

For **same-map lobbies**, direct online launches, switching maps, or private LAN play with up to 32 riders, follow the [multiplayer browser instructions](../MENU.md#play-with-other-people). The quickest test is `bash rooms/play.sh duo`: two real game windows, no bot. Use Y or F7 for global chat, `/map TEXT` for just the current build, and F6 in the browser to retry a lost connection. `check-lobbies` tests a LAN directory invitation, not an original single-map room.

## BattleSurf #1 and BombSurf #1 (Courtyard)

The two pinned **Lobbies** entries are separate unranked matches, even if both and a normal surfer use the same `surf_courtyard.bsp`. Each has up to 12 seats within the directory's overall limit. An empty match wakes for solo practice. The second player starts a 3-second freeze, then one life per round (Battle: 5 minutes; Bomb: 10 minutes). Late arrivals watch until the next round. Results last 8 seconds; survivors keep moving and can pick up a stick, but nobody can be hurt. Choose an ordinary map to leave combat. No map voting or rotation.

- **M1** / right trigger: swing. **M2** / left trigger: toss a ball if stocked, otherwise backhand. In Battle, swing about 0.4 seconds after tossing, as the ball comes down. Balls stun for 3 seconds; melee knocks out. A lance needs both hands.
- In Bomb, serve within 3 seconds. Swing as the bomb arrives. You do not have to look at it: anywhere in the half in front of you counts, when you click or as the bat comes round. A miss locks the bat for 1.38 seconds. The bomb knocks out; melee stuns. Watch for a fiery extra hit from the sending side.
- A hit ball curves towards whoever it was aimed at, even when your aim is a little off. A fire ball flies 30% faster and curves harder. You carry up to five, shown at the bottom left, fire balls first. A stick or a lance to pick up stands in a beam of light.
- The top of the screen shows both teams, who is still in, the score and the clock. In Bomb a gold frame marks who holds the bomb, a red one who it is after and a bat who hit it last. The edges of your screen turn red when it is after you, and an arrow points to it when it is out of view. Nothing tells you how far away it is: listen to the beep.
- Hold **Tab** for scores. **Tab + F** changes your preference between teams and free-for-all. A strict majority changes the rules at the next round boundary. The board also shows knockouts, times out and ping.
- A knockout sends the body flying from where the bat or the bomb met it. You see your own fall, then the last two seconds through the other rider's eyes (or from behind the bomb), then the landing. Everyone sees the knockout that ends a round. Click to skip, or to cycle riders while out. A stunned rider is shown from behind until they stand.
- The bomb and a hit ball glow in the colour of whoever they are after (in free-for-all every rider has their own), and the bomb's outline shows through walls and blinks with its beep. Fire balls burn.
- Every round starts with a clean map: thrown balls, dropped sticks and lances, bodies and the old bomb are gone. Whoever is still standing keeps the stick or lance in their hands.
- A dizzy rider sits down with the bat across the knees, spirals for eyes and birds round the head.
- `thirdperson`, `firstperson` and `freecam` work here too. On a ramp you lean on one foot and one hand; ducking adds the other foot.
- `hitboxes` shows what the match measures with, `hitboxes hit` (red), `hurt` (green), `collision` (white) or `pickup` (yellow) just one kind. A list at the left of the screen says what each colour is. The same four switches are under **F3**, *Hit boxes in matches*. Use `thirdperson` to see your own.

**Source-tree test:** `bash rooms/play.sh demo-lobbies` runs a private local directory and one game. Choose either arena. `host-lobbies` and `resume-lobbies` also enable both by default if the approved Courtyard is installed in the local maps directory. `WOS_ARENAS=0` skips auto-detection. Each player needs that same build. The relay does not distribute map data. Existing relays without arena support show **Unavailable**.

**Standalone directory operator:** compile the desktop and `room-relay` normally. Also build `cargo build --locked --release --no-default-features --features local-checker --bin wos-local-check` at the project root. Set these variables in the **directory relay's** environment before starting it:

```sh
export WOS_ARENA_CHECKER="$PWD/target/release/wos-local-check"
export WOS_ARENA_MAP="/absolute/path/to/surf_courtyard.bsp"
```

Either set both to trusted local absolute paths or leave both unset. The relay starts one headless checker process per mode and validates readiness before serving. A wrong BSP or broken worker at startup rejects that configuration. After startup a failed worker disables its own arena until operator restart. Ordinary rooms require neither checker nor BSP. Do not expose the checker's private stdin/stdout protocol. For isolated integration tests, use a fresh set of `rider0`…`rider31` invitations in `SURF_TEST_KEYS` and run `cargo test --manifest-path rooms/Cargo.toml --features relay --test arena --test courtyard -- --ignored --test-threads=1` with both variables above. Tests rewrite only those disposable invitations' address files.

## Internet directory

To keep a relay running after a shell closes or a host restarts, see [Linux service setup](service/README.md). That service also supports an explicit IPv4 port forward behind a router; the direct commands below require an assigned public address. A Steam-linked installation may offer a personal, pinned member invitation from **F11 → Use relay**. Steam credentials are never passed to the relay. A shared guest profile does not link an account.

Experimental self-hosting, **not** a hosted matchmaking service. One directory is one chat community and up to 32 simultaneous riders across all maps. Use a dedicated host with its own public IPv4 or IPv6 unicast address, local clock in sync, Python 3, OpenSSL and a firewall. Pick a location close to your players. Clients need outbound UDP and a route to that address family. No client port forwarding, P2P, DNS, hole punching or TCP fallback. Do **not** expose a LAN relay.

Build a compatible desktop and relay (the relay itself needs no GPU, game data or desktop). Use the exact 16-character version printed by the desktop, not the Git hash. On the host set `IP` to its assigned numeric public address and `REV` to that version:

```sh
# On a game machine:
cargo build --release --locked --manifest-path rooms/desktop/Cargo.toml --target-dir target
target/release/wosnext-rooms --room-version

# On the relay host, in a matching source checkout:
cargo build --manifest-path rooms/Cargo.toml --locked --release --features relay --bin room-relay
root="$HOME/surf-directory"  # must not exist yet
python3 -B rooms/tools/invitations.py --internet "$IP" --guests "$root" Blue Gold
rooms/target/release/room-relay --internet --directory --guests "$root/relay" "$(<"$root/relay/address")" "$REV" 32
```

- **Private by default:** omit `--guests` in both commands for invited players only. Distribute each `players/NAME` folder privately to just that person (keep `ticket` mode 0600). Never send `relay/`, its key, or the whole generated tree. Do not reuse identities across services. Use a separate unprivileged account for the relay. Permit UDP 44033 only for the intended audience.
- **Open guests:** with both flags, distribute **only** a copy of `public/` via a trusted channel for general access. The public profile contains no ticket. Anyone with it can take a seat and receive global chat. The relay assigns temporary `Guest…` names. An in-memory handle preserves the name on link recovery to the same process. These are not accounts: a new session can bypass a guest ban. For a moderated group use invitations, not open guests. The host can `mute`, `unmute`, `kick` or `ban` an exact name and `quit` to stop. Reserve the Guest prefix for the server.
- **Names:** on a relay with rankings (`WOS_CUP_RESULTS`) a guest is shown to everybody under the name they chose, with five digits that nobody can choose. Console commands such as `mute` and `ban` take that name too.
- **Operations:** use a provider with UDP abuse protection; handshake, queue and rate limits are not DDoS protection. Fresh guest sessions are capped at 4096 per process, two per second after a 32-person burst. Only racers of a running tournament have reserved places, up to half of the directory. Monitor capacity; no automatic scaling, federation or persistent moderation. Restarting clears guest identities and bans. Reissue profiles before the generated 30-day certificate expires, or immediately if compromised. A changed address or certificate requires a new profile. Clients do not fall back to a different server.
- **Automated startup:** for a guest-enabled distribution, copy just `public/` as `online/` beside the portable rooms executable (or in the source root for `./wosnext`). Distribute it over a trusted channel, not in a map pack. No flags needed. A player can replace it with `--set-online DIR` or ignore it with `--offline`. Do not bundle a ticket, private host files or a pointer into your own home directory. Run `bash rooms/tools/autojoin.sh` for the isolated profile-selection test. An optional `host` file beside `address` holds a plain host name such as `play.example.org`. Clients ask it first and fall back to `address`, so the relay can move to another IP without a new download. The port and the name in the certificate still come from `address`.
- **Players:** see [Join an Internet directory](../MENU.md#join-an-internet-directory). Everyone in the directory sees lobby presence, map/build, activity, cosmetics and global chat. The host sees network addresses and can read all chat. Only exact-map riders receive visual samples and map chat. No movement inputs or map files go to the directory.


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
Classic practice has no automatic reconnect, public discovery or TCP fallback.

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
ordered stream for membership and chat, and up to 20 Hz visual datagrams.
Unchanged riders send heartbeats. The directory batches samples over 8 ms,
thins distant traffic beyond 6144 units and never forwards poses across map
builds. Lost samples don't block the next one. Clients buffer roughly 100–175 ms
according to arrival jitter, snap across breaks and fade stale figures after
250 ms, hiding them at 450 ms. The HUD shows round-trip time to the relay,
not the full delay to another rider. All network I/O runs off the simulation thread.

Classic practice (WSR1) uses assigned accent colours. The multi-map browser
(WSR6) also shares the two RGB colours and a bounded cosmetic gear ID from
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
`ip`, Python and OpenSSL). LAN and public-address tests use aliases on an
isolated loopback device, not the Internet. `bash rooms/tools/quality.sh`
adds delay, jitter, packet loss and an outage, reporting encrypted UDP payload
bytes (not IP/link headers), chat delay and displayed pose age. `bash rooms/tools/reconnect.sh`
checks desktop recovery after a relay restart and that `leave` cancels retries.
`bash rooms/tools/flight.sh` additionally needs the local practice map,
zones and private movement fixtures. It compares a capture with and without
an impaired room, immediate leave/rejoin and relay loss, then checks the main
and three stage captures. Use `ROOM_SIZE=32` for the larger case.

Source experiment only. The normal game and checker don't depend on this
workspace. Don't distribute optional binaries with the default packaging
scripts; see [NOTICE](../NOTICE) for additional licence requirements.
