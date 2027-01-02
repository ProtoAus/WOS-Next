# Native map browser (Linux)

Start `./wosnext`. Solo play opens **Maps**. Search for a map and press Enter, double-click, or choose **Play solo** or **Get & play**. **Resume** returns to the loaded map. Use `--offline` to play installed maps without connecting, loading public boards or sending runs. Use `--classic-menu` for the old local picker.

The first start asks once what others should call you: up to 10 letters, digits or `_`. Lobbies, tournaments and your own times use it. Esc plays as a guest. Change it later with `name NEWNAME` in the console or under **Tournaments → Rankings**.

Maps, Story Mode and Events do not need the lobby server. If it is away, full or the connection drops in the middle of a run, play on: the game keeps trying to get back in by itself. Only BattleSurf, BombSurf, tournaments and joining somebody else need it.

Many maps use things from Counter-Strike: Source. Without it in Steam those surfaces look like plain concrete, brick, wood or metal, some props are missing, and the game says so once.

With a trusted Internet profile the launcher joins that relay. **Lobbies** puts occupied maps in this directory first, then fills one screen with available tier 1–3 Surf maps. **Start lobby** opens an empty map for others to join. It does not count a suggested map as an occupied room. An explicit multiplayer launch requires admission; reconnect with F6 if disconnected. For the first multiplayer build, `cargo fetch --locked --manifest-path rooms/Cargo.toml` caches the room dependencies for the launcher.

## Hosted map downloads

Public lookups are on by default in ordinary desktop play, including configured Internet launches, with the `menu-web` build feature. For an explicit local or LAN directory, add `--menu-web` to opt in. Select the exact map or edition in **Maps**, **Lobbies**, **Story Mode** or **Events**. No file is downloaded just because someone enters the room. When the live catalogue offers that build:

- With an explicit lobby launch such as `bash rooms/play.sh join-lobbies /path/to/Blue surf_anubis --menu-web`, a missing hosted map is fetched after admission. Interacting with the menu cancels that pending request before it starts. Map names supplied by the room never start a transfer.
- **Get & play** (Enter or double-click) downloads the map from World of Surf and continues through the normal Play checks. A standalone launch can download and play locally without a room. A **Get … MiB** button without “play” only installs. If you already have the BSP, **Timer & play** can install the missing timer after checking that the map matches. A failed repair leaves local play available. F5 retries the catalogue scan.
- A progress bar and footer show the transfer. Use **Cancel** or **F8** to stop it. Changing selections, closing the browser, losing the connection or a lobby build change prevents automatic travel; a completed map stays installed. Only one download runs at a time. Check the footer on failure, then retry. F5 rescans the catalogue.
- The client requests enabled Surf and Bhop entries from `play.proto.bar` over HTTPS. It accepts a direct verified origin file for pinned courses or a content-addressed redirect to `maps.proto.bar` (R2), not URLs from peers. SHA-256, catalogue size, supported BSP header, pinned timers and requested lobby builds are checked before the map appears. When no trusted digest is available the transfer fails closed. Nothing is uploaded to the map service. Private/custom maps still require manual installation.
- Files are published under `maps/` without replacing existing maps or timer files. A developer build borrowing the adjacent legacy install writes only to its own `cache/maps/`. If no timer is published the map is playable untimed. The client never borrows a similar name's zones or another edition's timer.

### Local and ranked times

- Tap **Tab**, right-click a recorded time on **Clean**, **Segmented**, **WOS TAS** or **WOS ranked**, then choose **Show demoline**. The line follows your position and labels the player's place, speed and energy at movement events. Compare up to eight together. Right-click again for **Hide demoline** or **Hide all demolines**.
- Public lines load in the background only when selected, without interrupting play. On a ranked stage, the game can extract the stage from a saved full run. Times with no published recording cannot show a route. Public records need online access and might not contain every movement marker.

- **Tab → WOS ranked** (W) loads the current public route first, then warms the map's stage and bonus records in the background without opening Maps. Visible riders get their public portraits or an initial when unavailable. F5 refreshes the selected route. The first 50 ranked clean times, WR and differences are public; the local clean PB is separate. Use the Maps leaderboard for more pages. Local clean, Segmented and WOS TAS remain separate tabs.
- Maps with WOS v1 zones support local timing, R to restart, `main`, `stage N` and `bonus N`. The six [verified course layouts](REPLAYS.md) still use pinned BSPs and timer data. The newer public `surf_null` zone revision uses the local timer; it does not replace the original verification pin or an installed timer. Local layouts can record [automatic submissions](REPLAYS.md#local-timers-and-automatic-submissions) for a Next service that accepts the exact BSP, zones and rules. Otherwise times stay on this computer. Local timers support ordered required linear checkpoints but not every optional or unordered gate, within-stage checkpoint, filter, cancel zone or movement override. Unzoned maps remain free play.

## Play with other people

A directory connects up to 32 people across all maps. There is no peer-to-peer setup: the relay groups riders on the same map and exact BSP build. You still move locally. Other riders are non-colliding; the relay can't finish a run or validate a rank. Use the same game revision and your own trusted maps. There is no built-in public server.

### Join an Internet directory

**Just launch `./wosnext`** if your distributor included an `online/` public profile. Without one, get a trusted public profile or your own private invitation from the [relay host](rooms/README.md#internet-directory). It pins that host's certificate. Never share a private invitation. Set it once:

```sh
./wosnext --set-online "$HOME/surf-public"  # test and save only the folder path
./wosnext                                  # connects on launch
./wosnext surf_anubis                      # joins the map automatically
./wosnext --check-online                   # optional test, no map or movement
./wosnext --offline                        # skip connections this time
./wosnext --forget-online                  # forget saved path
```

`--online DIR` still joins directly and remembers the path at normal exit if connected. Resolution order: explicit selection, `WOS_ONLINE`, saved `cfg/online.path`, then an operator-bundled `online/` guest folder. `--forget-online` only clears the saved path. No profile means no automatic directory connection. Use the **rooms** desktop for manual builds. Tools, capture, replay, private rooms and LAN never implicitly select an Internet directory. Keep LAN relays off the Internet. To test startup without real Internet traffic: `bash rooms/tools/autojoin.sh`.

### Times on the official World of Surf boards

Open **Account** and choose **Link Steam**, or press **F11** there or in the map browser. You do this once per computer, and only if you want to.

1. Your browser opens a World of Surf page. Sign in with Steam there. The game never sees your password.
2. The page shows four digits. Type them in the game. That's all: the button now shows your Steam name.

No browser on that computer? Choose **Copy address** and open it anywhere else.

From then on every clean best time of a surf map goes to World of Surf by itself, including the ones you already have. A server flies your recording again, command by command, and puts the time on the official board and into Story and Events when it arrives at the same finish on the same tick. The game tells you your rank, or what was wrong. Nothing is sent before you link.

- **Clean** means from the start zone to the end without loading a save. Main, stages and bonuses count, also a stage passed on the way through the whole map.
- Only times with a recording count: v0.1.0-alpha.6 or later, with `run_record 1`. Older times have no inputs to check.
- **Your copy differs from the lobbies'**: your map or its zones are not the ones the official boards use. Get the map again in **Free Play** and fly it again.
- Some maps have no official board for Next yet. Times there count for your medals in the game. Anubis, Boreas, Demise, Garden and Tensor 2 are among them: they run on movement code of their own that the boards cannot check yet.
- `run_send 0` in the console stops the sending. To unlink, open **proto.bar/ftesurf/board/link**. Times that could not be sent wait on your computer.

### Steam and personal times (configured installations)

Open **Account → Steam & records**, or press **F11** in the map browser. If already linked, you’ll see your times. **My progress** lets returning players use their verified profile for Story and Events when there’s no saved public profile.

1. Select **Link Steam**. Sign in through Steam in the browser that opens. Use your original WOS Steam account: **you can’t switch accounts on this invitation later**.
2. Check the account shown on the World of Surf page. In the game, select **Copy code** or press **Ctrl+C**. Switch to the browser, paste the eight digits with **Ctrl+V** and choose **Link my Steam account**. You can also type the digits manually. Never share the code or enter it in chat, the console or a profile field. **F11** hides or shows the code.
3. Return to the game. Wait for **Steam linked**; submitting the form alone doesn’t confirm the link. If the code expired, close the old tab and choose **Get a new code**. **Check again** only checks your current status.

If you see **Setup needed**, ask the host for the account helper and your personal invitation. Linking is optional. Guest access and public profile bookmarks are not proof of Steam identity.

Once linked, click a tab or use **Left / Right** or **Tab**. **F5** requests a fresh snapshot of your linked account, not the player you may be visiting on the public board.

- **Profile** shows published ladder totals, completion, playtime, tournament results, badges and roles when available. Story and Events still have their own detailed screens. Reviewed Next medals appear separately. No seasonal Halloween ladder is shown or credited.
- **Items** shows owned gear, colours and equipped state. Click a row or use **Up / Down**, then **Equip / Unequip** or **Enter**. Only the original service can approve changes. A public-only profile and lobby props are read-only; pick another spray to change cans. If a change is uncertain, refresh before retrying. This does not add models, weapons or abilities to Next, or change the local Rider editor.
- **Friends** shows original WOS friends and requests. Optional Steam matches are listed separately, not added to WOS. A host can match participating linked seats in the lobby Friends filter without exchanging Steam IDs. Open F11 or refresh it after a friend joins. Presence comes from WOS, not Steam. A private list or disabled service is not proof of an empty list.
- **Records** loads the original board in pages through its last supported offset. If a page changes, times out or hits a limit, the results can be partial. Refresh rather than assuming a missing time was lost.

- **F5** refreshes. Scroll your times with the wheel, arrow keys, **PgUp / PgDn** or the draggable scrollbar. **Home / End** goes to the first or last page. The counter shows the visible range. The board tag distinguishes original WOS results from verified Next times. The original public board is read-only; a new Steam profile might not have any WOS records.
- **Next** shows personal replay placements for supported native courses. **Next local** identifies separately checked main, stage and bonus times on other layouts. New best times go through the automatic sender when enabled. Open personal records refresh after confirmation; F5 also refreshes. `run_send 0` disables automatic sending. Declared saves are separate; replay checks are not proof of unassisted human play. No original WOS leaderboard is modified.
- **Multiplayer identity** (Linux rooms builds): on an ordinary launch with a trusted guest profile and the account helper installed, the game checks your existing link automatically. A supporting host can grant your personal seat without a second sign-in. In **F11** the Steam link and room identity are shown separately. **Refresh** retries if you're still a guest. A successful first link also requests an upgrade. No need to save a private invitation or restart.
- Linked players appear by their Steam nickname (up to ten letters, digits, `_` or `-`, or `Steam` if unavailable). The automatic lobby hides the relay suffix unless two players would have the same name. Use the displayed name for whispers and mutes. Your desktop can show the matching linked Steam portrait from its local cache, without uploading the image. Public profiles and configured contacts use their portrait when available. Unidentified players and recordings get a coloured player icon. The relay still uses unique aliases, not login names, Steam IDs, passwords or sender keys.
- Without a matching host, helper or link, the trusted guest profile still works. An explicitly rejected private join does not retry as a guest. Explicit `--online DIR`, `WOS_ONLINE`, LAN and saved private profiles keep their selected identity. `--offline` disables networking, the account panel and sender.

### Chat

Press **F7** in the browser or **Y** in play. **Enter** sends, **Esc** cancels. Existing key bindings win. Normal messages go to **everyone on this directory**, including people browsing and on other maps, not to other relay servers. Names and map tags are added automatically. The left-side chat window shows scrollable history from this connection. Drag or Shift+arrow to select, double-click a word, use Home/End or Ctrl+arrows to navigate, and Ctrl+A/C/X/V to select all, copy, cut or paste using the system clipboard. The closed HUD shows only recent messages and notices, not a permanent room banner.

- `/map follow me` — only riders on the same map build. This chat clears when switching maps.
- `/tell Blue ready?` — only Blue, yourself and the relay operator can read this. It isn't end-to-end encrypted.
- `/mute Blue` or `/unmute Blue` — filter that player locally, including after reconnecting.

In the console use `say TEXT`, `say_map TEXT`, `tell NAME TEXT`, `mute NAME` or `unmute NAME`. Messages are literal, not game commands. Use printable ASCII, up to 96 characters in the chat box. The relay allows three quick messages, then one per second. A new connection has no backlog.

### Two real game windows on one PC

```sh
bash rooms/play.sh duo                   # surf_anubis
bash rooms/play.sh duo surf_null         # or another installed map ID
```

This starts a disposable loopback relay and two complete game clients named Blue and Gold. No bot, public server or extra network setup. Switch windows with Alt+Tab. Move one rider forward, then look at them from the other window: bodies fade very close to the camera, including at a shared spawn. Press **Y** to chat, **Enter** to send, **Esc** to cancel. If you already bound Y, your binding wins; use the console (`say hello`). Each window has its own temporary profile, reduced frame cap and local copies of the selected BSP and optional Anubis/Null test courses. Close both windows to finish. No progress is saved. Requires Python 3, OpenSSL and disk space for both copies. These are live non-colliding riders, not a shared physics simulation.

For one window with an **artificial** rider for menu testing instead:

```sh
bash rooms/play.sh demo-lobbies
```

With the usual `surf_anubis.bsp` installed, the simulated test peer **Echo** appears on Stage 1. Select the lobby and press Enter to join it. Otherwise, open Maps and pick an installed map. The simulated peer is never added to LAN sessions.

### Different computers on a trusted LAN

The host supplies its own private IPv4 address and creates a **new** private directory:

```sh
bash rooms/play.sh host-lobbies 192.168.1.20 "$HOME/surf-lobbies" Blue Gold
```

Securely give each person **only their own** `players/NAME` folder. Never distribute `relay/`. Keep the relay running. For example, Blue on the host and Gold on their own machine (using the invitation copy at `$HOME/Gold`):

```sh
# Host, second terminal: auto-join this map after admission.
bash rooms/play.sh join-lobbies "$HOME/surf-lobbies/players/Blue" surf_anubis

# Second computer: optional connection check before starting. Then select
# Blue's occupied lobby in the browser, or append surf_anubis to auto-join.
bash rooms/play.sh check-lobbies "$HOME/Gold"
bash rooms/play.sh join-lobbies "$HOME/Gold"
```

The check occupies the invitation briefly without loading a map or sending movement. Never use the same ticket twice. `./wosnext surf_anubis --lan-lobby /absolute/path/to/Blue` is the direct form; omit the map to browse. Choosing a map in Maps automatically groups you with everyone playing that **exact build** in the same directory. An occupied-lobby join checks there is still a matching player before switching. Other builds remain visible in the directory but not in your in-game roster.

**Recovery:** Directory sessions retry a dropped link with increasing delays (about 1–32 seconds). Use **Reconnect** or **F6** to retry now, then resume the map. Check admission errors manually. `leave` cancels automatic retries. If the host stopped, they can restart with the original trusted invitation set (one-day certificate), same address and game revision:

```sh
bash rooms/play.sh resume-lobbies 192.168.1.20 "$HOME/surf-lobbies"
```

Restarting clears relay bans/mutes. Use fresh invitations if someone must stay out, or if the original certificate expired. The directory protocol is now WSR6: update the directory relay and clients together. Classic single-map WSR1 stays separate.

For manual loopback games use `--lobby` instead of `--lan-lobby`. Use a separate set of invitations for this protocol: start `room-relay` with `--directory` (after `--lan`, if applicable). Existing `host`, `join`, `demo` and direct `--room` invitations retain their original single-map protocol. The `check` launcher is for those original invitations, not the directory.

**What's shared:** everyone on this relay can see your assigned name, current map ID, map content digest, two rider colours, a cosmetic loadout number and available course activity, including for custom maps. Join only if you want to disclose that information. The menu never sends a BSP, folder path, input recording or save. A committed map change publishes the new activity. Only poses and `/map` chat are restricted to the same lowercase map ID and BSP digest. Ordinary chat is global to this directory. Practice stages and bonuses share that space. A directory row can count multiple builds of the same map; selecting a specific person checks their build before switching. Proximity, name and presence do not prove a run or a Steam identity. `leave` disconnects, `join` in the console retries. In directory mode losing the connection suspends movement and brings the menu back, except during a tournament: there you keep racing while the game reconnects. No public matchmaking, player accounts, cross-relay search or rank submissions are provided by this mode.

## Browse

- **Maps** opens on **Surf**. Maps are grouped by tier, from 1 through 10 with unrated maps last. Each row has a tinted tier label; thin dividers separate tiers. Wheel and trackpad scrolling is smooth; drag the scrollbar to jump directly. Click **Bhop** to switch, or use **F1** to toggle modes. Other modes stay out of this list. Type a name, choose a tier (`?` = unrated), toggle Installed. Tab / Shift+Tab cycles all, timed courses and free play. F5 refreshes; Delete clears the search. Page Up/Down, Home/End, wheel and scrollbar navigate. Single click selects; Enter, double-click or Play loads an installed map when admitted. With public access enabled, missing hosted builds have a [download action](#hosted-map-downloads).
- **Map builds**: compatible Momentum and CS:S editions share a single row, including matching `_css`, `_remix`, `_fix` and `_ksf` releases. Explicit catalogue relationships take priority. Conflicting sources and different modes are not combined. **Prev build / Next build** or **Ctrl+Left / Ctrl+Right** cycles the available builds. Search any edition by name. Your selection lasts for this session. Exact searches can temporarily override that choice; filters apply to each build. The highlighted build determines the actual BSP, route strip, live players and times. The leaderboard source is a separate choice. Lobbies and mission destinations keep their exact map IDs.
- **Lobbies**: no filters. Pick an occupied map for its roster, or switch to its leaderboard. Players opens the right rail or, at narrow widths, a drawer. Search by name or map, select a player to inspect their lobby, then explicitly join. Inspecting a stage doesn't move you there.
- The fixed row uses **M** for Main, **1, 2, …** for individual stages, **B1, B2, …** for bonuses and **B2.3** for a staged bonus. Use Left/Right or wheel over a long strip. The separate live line lists current activity, not record holders. Click the source button to rotate WOS, CS:S and Momentum Clean. Scroll the board independently; `<` and `>` page through longer results.
- F2 bindings, F3 HUD, F4 Rider, F10 quit. **Tournaments** hosts, watches and rejoins a cup on a server that supports it, see [TOURNAMENTS.md](TOURNAMENTS.md).
- **F8** installs an update when the corner of the screen offers one, see [Updates](RELEASE.md#updates).

## Key bindings

Press **K** in play (default) or **F2** in the browser. The menu opens on movement keys. **Scroll up** or click the blue hint to reveal **Sensitivity** (mouse, 0 to 1) and **Turn speed** (turn keys and buttons, 20 to 420 degrees per second). Drag a slider or click its number to type an exact value, including decimals. Enter accepts the number and Esc cancels the edit. **Apply** or **Ctrl+Enter** saves both settings and key changes.

With a controller connected, the same window opens on its **Controller** tab. See [Controller and Steam Deck](CONTROLLER.md).

## Story Mode and Events

- **Story Mode** and **Events** show the published WOS missions. Left/Right changes chapters; Up/Down or the wheel selects a mission. Each target shows its medal and trophy value. Only the best medal counts. With public boards enabled, the three fastest all-time WOS Clean runs for that exact main or bonus appear below the targets. These are route records, **not** event standings.
- **Account** next to Rider summarizes your bookmarked profile's trophies, medals, unlocked chapters and progress. Select a ladder to inspect its goals. **Steam & records** (F11) remains available on configured installations.
- **Tab** switches between Missions and Top 100. Selecting a rider temporarily shows their medals, rank and (when available) route PB. **Back** restores your saved rider. **Clear rider** removes the bookmark, not your Steam link. F5 refreshes. The mission screens do not accept pasted IDs or profile links.
- **Play map** or Enter opens the corresponding main (free play without a Next timer) or a supported timed bonus. **Every clean finish on this PC counts:** the game reads the times it saved in `runs/` for the installed build of the map and adds the medals, trophies and chapters they are worth to what WOS has published for you. Nothing published is ever taken away, and segmented or practice times do not count. Going offline does not create a substitute ladder. You can still open installed maps through Maps.
- Opening a ladder reads `proto.bar/ftesurf/board/api/story` but does not automatically download maps. Public map lookups use `api/map` with a resolved public viewer when available. Existing lobby marks resolve via `play.proto.bar/api/board?story=me`. No credentials, recordings or local times are sent by the mission screens. `--offline` disables these lookups; manual builds need `--features menu-web`.

## Rider

Open **Rider** in the browser. Choose armour and visor/trim independently. Rotate with Left/Right; cycle eight poses with Space or Enter. **Players** opens the roster; Escape returns to the preview, then to Lobbies. Your own view stays first person on the map. The bottom switch changes only how you see other players.

For exact colours, use the console: `rider_shell #252F41; rider_trim #37B5FF` (six hex digits or decimal RGB). Normal sessions save on clean exit; `writeconfig` saves now. `--factory` ignores saved settings and skips automatic saving. Changes reach other lobby players without a respawn. Classic single-map rooms instead use assigned accents. `rider_model 0` draws outlines; `rider_model 1` restores animation.

### Camera and sound

- Open the console with the backtick key. `thirdperson` follows your animated rider; `firstperson` restores the view from your eyes. `cam_idealdist 128` sets the preferred distance (48–320 map units). The camera pulls in near walls.
- `freecam` toggles an orbit around the rider. Move the mouse to look around without steering; `freecam front` points straight at the visor. Run `freecam` again to return to your previous view. Try `bind v freecam`. This isn't noclip: movement input, player aim and timing stay with the rider.
- A hard wall stop pulls the camera back to follow the wreck. Move the mouse to orbit. It stays on the settled wreck until a new key, mouse button or controller button press. Held keys don't dismiss it. Your press still takes effect and the timer keeps running. `rider_crashcam 0` disables the view change but keeps crash effects. Automatic map teleports don’t pull the camera off the wreck. A level change or replay clears it.
- Interactive play starts audio automatically. Set `volume 0.35` for the normal level, `volume 0` to mute or launch with `--no-sound` to skip the mixer and sound bank. `--sound` remains available for scripted sessions.
- Footsteps, jump takeoffs and hard landings follow the surface underfoot. A normal jump has a light takeoff and no landing thump. A fall faster than 350 units/s has a firm foot contact. Water depth switches between sloshing and wading. Wall hits use metal, wood or concrete effects.
- A soft, centered wind warns when an air strafe approaches speed loss, not on every A/D change. Air rush fades in above 1,500 units/s, including falls. The smooth ramp scrape plays separately, toward the bank.
- Source maps use the material’s `$surfaceprop`, including patches, the dominant layer of blended ground triangles (`$surfaceprop2`) and model surface properties on solid props. Unknown properties and legacy maps use concrete. Material IDs are prepared with collision at map load. Sounds only query nearby collision within a fixed work limit: there is no render-face scan or disk read on a step.
- Local Steam Source 1 archives supply up to 76 named WAVs, including four variations for each of 17 footstep families, wind and strafe effects. These are decoded once into RAM (under 10 MiB); the startup log reports the count. The mixer falls back to concrete, then generated effects. No Steam samples are copied into the game, cache, recording or network. RagMan's mechanical breakup and electrical snaps remain original synthesized effects.

### Rig lab

Press **F4**, then **L** (or click **Rig lab**). Choose Pulse (a two-handed cosmetic tool), Pack, Both or None. The setting `rider_gear 0..3` saves normally and syncs to directory peers. Equipment is shown on nearby detailed models; it has no damage, collision or special permissions. Watch the robot blink every 5–7 seconds. Aim, pose, inspection and crash controls affect the viewer only.

- In `thirdperson`, turn in place: the waist takes about 52° before the boots step around. Walk diagonally or backpedal to see the hips follow the stride while the visor keeps looking ahead. Jump and switch A/D to reverse the balancing motion.
- **H** cycles Model, Sockets, Capsules and Surface. Hover a marker to see its name, or a body part in either probe view. Gold marks the contact and its normal. Capsules means 11 rounded limb/neck/hand volumes and 5 oriented armour boxes; Surface tests the detailed mesh instead. The halo and wireframes are inspection aids, not the movement hull.
- **T** cycles Flat, Steps, Ramp L, Ramp R and Air. With None or Pack, a standing carve uses one boot and one glove. Duck to plant the second boot for three points of contact. Pulse keeps both hands on the tool. The viewer uses example surfaces; nearby riders use local map collision. Neither changes movement.
- Sliding fast throws short sparks from the boot and any braced hand, with a little dust at the sole. `r_drawparticles 0` switches them off along with map particles.
- **P** pauses, **B** holds the visor shut, **K** previews a crash. L returns to the paint controls. The natural blink is independent of colour and never transmitted.
- `rider_probe 1` (fast) or `2` (detailed) draws a local crosshair probe normal on animated room riders; `0` disables it. Not network authority or a damage system.
- Launcher builds include Box3D by default (`WOS_BOX3D=0` for Light). For a quick demo, even with a previous Light build: `WOS_BOX3D=1 ./wosnext --sound`, then **F4 → L → K**. In Model view watch the shoulder and hip release. **P** freezes the fall. The viewer has a test floor; in play, oil spatters and spreads only where it finds ground. Sound is optional, uses `volume` and doesn't require Steam content.
- `rider_crash 2` (default) uses Box3D on hard local wall stops if built in, otherwise Light. `1` forces the lightweight fall and `0` disables in-game crashes. For a local duo with physics use `WOS_BOX3D=1 bash rooms/play.sh duo`. The viewer always chooses the best available solver. `rider_breakage 0` keeps the joints intact. `r_drawparticles 0` hides the spark, electric arc and oil effects without disabling physics.
- Full crashes use nearby finite collision faces from the map, including sloped terrain, props with collision and platforms at their impact-time positions. Work is capped at 2,048 triangles, nearest solids first. Very dense areas and pieces travelling beyond that patch can miss contacts. Maps without usable faces (including legacy clip hulls) can fall back to a flat floor and wall. One local cosmetic doll simulates for up to two seconds; the crash camera can hold the last pose without running the solver. No change to surf movement, recordings or other players. For binary distribution include Box3D and embedded dependency notices; see [NOTICE](NOTICE).

## Optional public leaderboard, portraits and photos

Plain `cargo build` adds no HTTP dependencies. For the online features install development packages for libcurl (7.85+ with asynchronous DNS), json-c and libjpeg. `./wosnext` detects those dependencies and enables public lookups automatically for normal play. Tools, scripted launches and private or LAN directories do not implicitly enable the public map browser:

```sh
./wosnext                                         # browse without a room or join a configured relay
bash rooms/play.sh demo-lobbies --menu-web        # Echo demo + public records and media
bash rooms/play.sh join-lobbies /path/to/Blue --menu-web
```

For manual builds pass `--features menu-web` to Cargo. Permission to use a private directory by itself does not enable public map requests. With public access on the game requests the public map catalogue from `play.proto.bar`, explicitly selected hosted maps and timers from `play.proto.bar` and `maps.proto.bar`, selected public map/route/source and public avatar handles from `proto.bar`, and available background UUIDs from `dl.proto.bar`. Those services see your network address and the requested resources. No sign-in tokens are used. Only catalogue slugs are eligible for board lookups; a private-only map isn't sent to the leaderboard service. For public builds without local art, the browser can also request the shared photo index from `play.proto.bar/ftesurf/media/mapmeta.txt`. Optional media failures leave initials and thumbnail placeholders. An account link, Steam friends import and verified lobby portraits would require a separate trusted service.

For this private protocol an optional local `contacts.tsv` inside **your invitation folder** supplies display preferences. Each line is `InvitationName friend` or `InvitationName player`, optionally followed by a 12-hex public WOS avatar handle. No arbitrary picture URLs, Steam IDs, passwords or keys. This is a local label for a trusted invitation, not a verified relationship. Friends shows matching members currently connected; All Players shows members of this directory, including those in the menu.

## Rendering

Lobbies, Maps, Story and Events use a softly filtered local thumbnail behind the menu. With public access enabled, the selected public map's full-size photo fades in over 320 ms once decoded. A missing photo leaves the blurred preview in place; without a local thumbnail, the photo fades up from the plain menu colour. Only the background softens, not the list, labels or buttons. Scrolling past a map never displays its late photo on a different map.

By default the full-screen browser submits its cached UI without rendering the 3D world underneath. The menu uses a 60 FPS cap before loading a level and a 120 FPS ceiling over a running level, respecting lower in-game caps. Simulation and networking continue. Closing the browser restores normal rendering and frame pacing. Screenshots and user-enabled scene blur retain the normal render path.

## Data layout

Alongside the existing `maps/` directory, the browser understands `data/mapdl.txt` (FTESURF-MAPDL 1), `data/mapmeta.txt` and `gfx/mapthumbs/hd<N>.dds`. Use a matching set from an authorized installation. The reader checks dimensions, WOSM layout key and cell bounds before copying BC1 blocks; it doesn't re-encode the photographs. Only visible cells are requested. Missing metadata is supported. Do not distribute proprietary maps, unlicensed pictures or personal data with the engine.

The listing displays **Main** podiums separately from live players. It prioritizes the selected full board and visible rows, then warms up to three nearby rows, not the whole catalogue. A bounded local cache in `cache/menu-v1/` reuses public top-three previews (10 minutes) and decoded portraits (6 hours) between launches. Expiry is checked on read, not a deletion schedule. The cache is disposable; remove it with the client closed. `--factory` skips it and F5 bypasses cached previews. An optional snapshot at `data/podium.tsv` supplies immediate fallback times. The snapshot is UTF-8, first line `WOS-PODIUM 1`, then tab-separated rows, in official rank order per map/source, with no header:

```text
map_id    source    rank    milliseconds    display_name    avatar_handle_or_dash
```

To convert a previous client's cached public Main pages without network access, in a **source checkout** run:

```sh
mkdir -p .local/map-picker
python3 -B tools/menu_podiums.py /path/to/ftesurf/data/boards > .local/map-picker/podium.tsv
```

That ignored local path is used only if `data/podium.tsv` is absent. A cache is incomplete, not a fresh leaderboard. Its file contains public display names and pseudonymous portrait handles; keep it private. Portrait downloads require public access. Stale and missing records are never substituted for another map or route.

Use a public exact map ID, source `0` WOS / `1` CS:S / `2` Momentum, Clean Main only, ranks 1 through 3. Empty places stay unfilled. The client doesn't create a snapshot on the server or populate missing ranks with guesses.
