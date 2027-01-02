# Tournaments · casual and server-verified multiplayer

Use an updated **rooms desktop and directory relay**. A single-map invitation or offline session cannot host a cup. Older peers can still use ordinary rooms. Tournaments are optional: a separate relay-offered QUIC stream leaves ordinary map, chat and pose frames alone. No third-party account or public leaderboard supplies the results.

## Host or watch

1. Choose **Tournaments → Create tournament**. Others use **Watch** in Lobbies or Tournaments. A viewer can join during play. The host starts seated and can seat or unseat anyone before the veto. A room supports 2–8 racers and up to 24 people including viewers, subject to directory capacity.
2. Pick **3, 5, 7, 10 or 15 minutes** (default 5). Use the individual **T1** through **T10** boxes in any combination. At least one tier must remain selected. Click a candidate map to reroll just that map. The shared preview holds up to 16 distinct timed surf maps from the host's catalogue. If all eligible maps are displayed, add tiers to get replacements. A large catalogue with public thumbnails requires the normal menu-web permissions.
3. With at least two maps per racer, choose **Begin veto**. Each racer bans one, then picks one in reverse order. On **Choose a map**, select a thumbnail and confirm the named choice. Every turn lasts 20 seconds before an automatic choice. The picks are shuffled into the schedule with one reserve. On **Maps locked** review racers and watchers, then the host chooses **Start tournament**.
4. Installed maps load automatically. If the selected map or timer is missing, use the normal Maps **Get & play** flow. A host cannot supply a download URL. Have the same builds installed before launching, especially for large maps. The first racer’s loaded build pins the round; with server verification it is the server's build. Somebody who loads slowly joins when they are ready, also after the others started. Viewers never block it. A map the server cannot run is drawn again during setup, and is replaced if it breaks later.
5. Practise for up to two minutes, or start early when every racer readies. Use **F4** (if unbound), **Y → !ready**, or click **Ready** with the chat pointer or the tournament page open. A five-second countdown resets everyone to the main start. Only the fastest clean full-course time this round counts; no personal-best requirement. Use normal physics, normal game speed and the main course.
6. The top strip shows current attempts; the roster shows round bests. Portrait positions use actual stages or gates, not raw distance or a projected finish time. Maps without milestones show run clocks instead. During **Last run**, only already registered attempts with a target to chase continue. No new starts. A reset ends the ticket unless the game preserves the same running full-course clock, as on a later-stage retry.
7. DNFs drop first. If everyone finishes, the slowest drops, including exact ties for last. All tied or all DNF means no elimination. Results last 12 seconds, then everyone follows the next map or sees the champion. The reserve breaks a deadlock; if there is still no sole survivor, first place is shared. Use **Esc → Tournaments → Leave** when finished.

### Crashes, lost connections and reboots

Your place belongs to you, not to your connection. Close the game, crash, reboot or lose the network, start the game again, and it puts you back by itself: same tournament, same seat, your times of this round kept, and the host role too.

- **Short drop:** keep surfing. The game says **Connection lost. Reconnecting, your place is kept.** and sends the rest of the run afterwards. A run that ends while you are offline still counts if the connection returns within a minute and before the round is decided.
- **Crash or reboot:** the running attempt is gone, your best time is not. You start again at the main start with the time that is left. After a crash the server can need about seven seconds to let go of the old session.
- **Nobody waits long:** the round goes on without you. At the end a run that was under way gets 15 seconds to come back. No time by the end of the round is a DNF, as for everybody else.
- **Everybody gone:** the tournament stops between rounds and waits 15 minutes. If the host is away for 30 seconds, the next racer can run the setup; the host gets the role back on return.
- **Leave** is a decision, so nobody waits for you, but **Rejoin** works until the round is decided. If only one racer is left, the others have a minute. Being kicked or banned is final.
- **Guests** are recognised by a key in `cfg/tournament.seat`. It exists only while a tournament keeps a place, works only for that server, and is ignored after 20 minutes. Linked players and invited members need no file.
- A **restart of the relay** ends its tournaments. They are in memory only.

### Spectating

Watchers and eliminated riders follow the active racers. **Jump** (your `+jump` binding) cycles first person → third person → freecam. **Mouse1 / Mouse2** select next / previous racer. Freecam uses movement keys, mouse look, duck to descend and speed to boost. Switching subjects leaves freecam. The camera uses the full-rate rider stream with 68 ms nominal interpolation buffering (ordinary ghosts use 100 ms). First person adds no second yaw or position filter. Third person eases rotation and pulls in immediately near walls. Spectating does not publish a local player or camera pose.

### Rankings, medals and ratings

On a server that keeps results, the Tournaments page has a **Rankings** button: everybody's place, rating, medals and number of tournaments, with your own line on top. The rating also stands beside every racer in a tournament. At the end the page and the HUD show who came where, the medals and how much each rating moved.

- **Medals**: gold for the winner, silver with three or more racers, bronze with four or more. The last one never gets a medal.
- **Rating**: everybody starts at 1000. Each tournament is compared as a duel with every other racer: finishing ahead of somebody strong gives more than finishing ahead of somebody weak. The first five tournaments count more, so that a rating settles quickly.
- **The same opponents again and again** pay less and less within a day. The first three meetings count in full.
- **What counts**: only times the server simulated itself, with at least two different people, and a winner who finished a map. Leaving counts from the moment you leave, a crash does not: you have your seat back as usual. Somebody the host kicks counts for nobody.
- **Who you are**: with a linked account your results belong to it. Guests are recognised by a secret file in their own game folder, `cfg/racer.key`, which is different for every server and never shown to other players. Guests choose a name under **Rankings**. Deleting the file starts over. Copy it with the game folder to keep your place on another computer.

### Scoring and relay setup

The tournament page shows the directory’s scoring policy. The host cannot change it. **Casual** is the compatibility mode when no server simulation is configured: the relay validates race windows and membership but trusts client times. **Verified** refuses all client timing and progress claims. A seated player streams ordered in-game movement commands and view angles during the race, not chat, menu text or player coordinates. This is independent of personal record uploads. A trusted per-racer headless simulation runs the course clock, start, reset, checkpoints, finish and overtime eligibility. Server receipt time defines the deadline; inputs already received are drained before sealing results. Nothing ever falls back to client timing. A checker that fails is started again for that one racer; the run is lost, the seat and the times are not.

Noclip, loading a save, `setpos`, stage and bonus practice or changed physics are fine during a round, but that run does not count. **Restart** then goes to the main start, and the next run counts again. The same applies after the game stood still for more than three seconds.

To require server scoring for every tournament on a directory, build `cargo build --release --offline --locked --no-default-features --features local-checker --bin wos-local-check`. Set both environment variables in the **relay's** environment before starting the normal directory command:

```sh
export WOS_CUP_CHECKER=/absolute/path/to/target/release/wos-local-check
export WOS_CUP_MAPS=/absolute/path/to/trusted/maps
```

To keep results, also set `WOS_CUP_RESULTS=/absolute/path/to/results.txt`. This needs verified scoring. The relay only ever adds lines to this text file, one per racer and tournament, and works out the ratings from it when it starts. It holds names, times of day, places, and account handles or the fingerprint of a guest's key for this server: keep it private and back it up. If the file cannot be used, the relay says so in its log and runs without rankings. To take somebody out, stop the relay and add a line `remove WHO` with the word that stands for them in the file.

Keep the checker on the same movement revision as the clients and directory. `wos-local-check --local-job-info` reports the revision. Use the operator's own read-only supported BSPs and timer definitions, including `zones/local/` where applicable. The folder may hold links to maps kept elsewhere. Surface textures are not needed. Never use client-provided paths or host uploads. The first racer and the server must agree on the BSP; the server's zone definitions and default movement rules win. Native pinned maps and supported local timer courses use their respective movement paths. The pool preview still comes from the host's catalogue, so install as many of the usual maps on the server as you can. The server loads each map of the pool once during setup and the menu draws others for those it cannot run. Budget one headless world per racer, at most eight at once per relay: **Begin veto** reserves them, so a second large tournament has to wait for the first. The live input path uses standard 15 ms ticks. Inputs are numbered from GO, kept by the game until the server confirms them, and sent again after a reconnect. Old tournament builds must update to the WSC3 stream. Ordinary WSR6 map rooms are unchanged.

Verified means server-simulated tournament results, **not** account eligibility, proof of human play or record uploads. Ratings belong to one server. The relay holds running competitions in memory. Normal personal recording settings remain independent. Lobby places are held for racers who are away, up to half of the directory.

### Development

Build the room client with `cargo build --offline --locked --release --manifest-path rooms/desktop/Cargo.toml --target-dir target --features menu-web,box3d` and the relay with `cargo build --offline --locked --release --manifest-path rooms/Cargo.toml -p surf-rooms --features relay`. Use the local build queue where required. See [room setup](rooms/README.md) for trusted invitations and directory configuration.

For the local state-machine tests run `cargo test --offline --locked --manifest-path rooms/Cargo.toml -p surf-rooms --features relay --lib`. For the desktop run `cargo test --offline --locked --manifest-path rooms/Cargo.toml -p wosnext-rooms --features menu-web -- tournament spectator ui::cup`. `rooms/tests/tournament.rs` uses the same disposable `SURF_TEST_KEYS` invitations and isolated namespace as `rooms/tools/test.sh`. Run `cargo test --offline --locked -p surf-rooms --features relay --test tournament host_racer -- --ignored` in that fixture for casual mode. `crashes_and_dead_links` cuts the connection of a racer and of the host. The `live_judge` and `a_judged_run` cases additionally require the checker, operator-owned `surf_fixture_0` through `_3` courses with a 135 ms straight finish and the two verification variables. `rooms/tools/cupmaps.py` makes these courses from your own `surf_anubis.bsp`. The ignored desktop tests `both_sides_agree` (also `WOS_CUP_MAP`, any installed map) and `practice_then_restart` (`surf_staged`, two stages) compare the game with the checker tick by tick. Never use live invitations.
