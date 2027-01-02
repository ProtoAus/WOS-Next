# Local replays and verification (Linux)

The desktop and `wos-check` use the same native player step and course timer.
The checker needs Rust, GCC, Make, binutils, libzip and liblzma development
files, but no display, game installation, graphics compiler or account.

```sh
cargo build --release --locked --no-default-features --features checker
./target/release/wos-check --bench /path/to/maps
```

Supply your own matching `surf_anubis.bsp` and `zones/local/surf_anubis.json`
under that maps directory, and the same two files for each other map you want
to check: `surf_boreas`, `surf_demise`, `surf_tensor2`, `surf_null` and
`surf_garden`. `--bench` measures map load and a repeatable 8,000-tick
movement workload, **not** a completed route or server capacity. To compare two
builds, run `--probe-trace /path/to/maps` on each and compare their stdout. Each
line is a tick, pre/post map-event player fields (float bits in hex), then timer
state. No traces or maps are bundled.

To try one stage, [build the desktop](README.md#build-on-linux). Use a new `.wosc` path and run
both commands with the same content and build revision. Example for stage 2:

```sh
./target/release/wosnext surf_anubis --practice --capture-stage 2 stage2.wosc
./target/release/wos-check maps stage2.wosc
```

Choose `--capture-stage 1`, `2` or `3` or use `--capture-main attempt.wosc`
for a whole course. Start at the selected box. The first qualifying finish
writes the file. **You can retry without quitting.** Use your restart key or
`main; stage 2` in the console to start stage 2 again. A hold, rewind, load,
rule change or automatic return to the start interrupts that attempt. A fresh
restart discards abandoned commands. It never joins attempts across saves.
Stages 1 and 2 end on handover, stage 3 and main at the course finish.

For a ramp-by-ramp breakdown of a stage captured from rest, try
[SurfLab](tools/surflab/README.md). This optional offline tool can also test
alternative lines in memory. It prints a report, not a playable recording.

A finished run from the regular recorder can be checked as well, also one with
saves and rewinds in it, flown over several days:

```sh
./target/release/wosnext --export-run runs/surf_garden/NAME.run run.wosc
./target/release/wos-check maps run.wosc
```

That works for main and stage runs on all six maps, not for bonuses. The file
says which map it is for. `--stage N` at the end of the first command takes a
stage out of a longer run, from the last restart to where that stage was done.
The run itself need not have a finish for that. Stages flown one after another
without a restart have a recording each and need nothing special.

The new file holds only the commands that led to the finish, from the last
restart on, in one unbroken line. It is written only if that line, flown in one
go, gives the recorded run tick for tick. The command prints the route, the
ticks and the number of parts the run was flown in. That number is a label, the
checker does not prove it. It refuses a run that does not begin at a restart
(or more than about ten minutes after one), and one from another movement.

The file says whether it is one go, from the start of its route to the first
finish, or a longer line. A longer line names the restart it begins at. It may
pass other stages, falls and restarts, which the checker plays as the timer of
the game does, and it has to end on the very tick that completes the route. A
stage on the way has the time that the game showed for it, as in the
leaderboard: it may be entered at speed.

Direct capture and normal playback checks default to 60,000 commands (15
minutes including time before departure). `--export-run` also supports longer
finished recordings, up to four hours. To replay one over the default limit,
use `wos-check --job maps run.wosc 960000`.
These opt-in developer fixtures contain movement and view commands and are
separate from the regular practice recorder and `.run` saves. Keep them private.
Version 2 includes the route and does not read earlier experimental tapes.
For diagnosis `wos-check --trace maps stage2.wosc` also prints the tick trace.
`wos-check --bench maps stage2.wosc` requires a valid finish, then times nine
warm replays of the same decoded file. It counts all commands including the
start-box run-up. Load time is reported separately; file I/O and decoding are
not part of the replay measurement.

For local batch processing, `wos-check --job-info` prints the protocol,
revision, maps and default byte limit. `wos-check --job MAPS FILE [MAX_TICKS]`
reads a private, immutable, seekable `.wosc` in chunks. The default is 60,000
commands. An operator can opt into a limit of up to 960,000 commands (four
hours including the start-box wait). This does not change the desktop capture
limit. Exit 0 with `WOS1 checked` means the finish replayed, exit 2 with
`WOS1 rejected` means invalid format or replay, and other failures mean no
verdict. After `rejected` come two words: `format` with `version`, `length`,
`damaged` or `other`, or `replay` with `unfinished`, `restarted`, `continued`
(more input after the finish), `time` or `other`.

A recording belongs to one movement and one set of rules around it: timer,
zones and input format. Changing the movement's sources in `motion/` gives a
new name by itself. For the rest there is a number in `src/contract.txt`. A
test fails when one of those files changes and says how to decide whether old
recordings are still good.

A successful replay means the local simulation matched the claimed finish,
**not** that somebody played live, or that the run is ranked. The checker sends
nothing.

## Local timers and automatic submissions

On a configured installation leave `run_record 1` and `run_send 1` on. Start a route normally, or use `main`, `stage N` or `bonus N`. An eligible personal best (PB) starts the sender in the background. It also checks for unfinished submissions shortly after launch. A saved time is **not** a confirmation. That sender does not write to the public WOS leaderboard; TAS posting still needs separate confirmation.

- The six pinned native layouts retain their own checker and `.wosc` format. Downloading a zone file does not add a native layout.
- Other playable timed layouts use the local BSP mover. Their time-only rows stay in `runs/local/<map>/`. An interactive session also keeps a `.wosl` command replay of the best of each route there, with or without a sender. It contains the route, movement commands, view angles, clock, declared segment count and exact map and zone identities, not BSPs, zone files, save states or raw keystrokes. Old time-only rows can't be submitted retroactively.
- The updated sender checks which builds its server accepts **before** uploading these replays. Until the server supports your exact build and recording length, your times stay local. Eligible main finishes, stage splits, standalone stages and bonuses are replayed separately from native courses. A confirmed placement appears under **Next local** for a linked account. Checkpoint and movement rules can differ from WOS; see [Maps](MENU.md#hosted-map-downloads).
- Clean and declared segmented PBs are separate. For segments, use a save from the same attempt in this session. The recorder needs a continuous input path from a valid start; a position restored only from disk, practice or missing history is not sufficient. Restart after enabling recording or returning to standard movement. A successful replay confirms the clock, not who produced the inputs or whether saves were used.

The download has no sender. There, [Link Steam](MENU.md#times-on-the-official-world-of-surf-boards) sends the same `.wosl` recordings of clean runs to the official World of Surf boards, signed with a key that stays in `cfg/account.key`. `cfg/account.sent` notes what became of each.

Use `run_send 0` to stop automatic sending, or `--offline` for local play. Previously saved eligible recordings can be picked up when sending resumes.

### Checking local timer inputs (Linux)

```sh
cargo build --release --locked --no-default-features --features local-checker
./target/release/wos-local-check --local-job-info
./target/release/wos-local-check --local-job-build /path/to/maps map_name
./target/release/wos-local-check --local-job /path/to/maps /path/to/run.wosl 60000
```

This CPU-only target uses the same build tools as the native checker plus Python 3. Use trusted, read-only `<map>.bsp` and `zones/local/<map>.json` (or `zones/dl/<map>.json`) files. The last argument limits commands, including run-up. A server must pin the checker and approved layouts, authenticate senders and isolate replay jobs. Don't accept a client-supplied map or treat a file digest as a verdict. `WOSLOC01` identifies the local replay rules as well as the encoding; change it if local movement or timer semantics change incompatibly without changing the shared course ID. Maps whose speed pads follow the map's own settings only since v0.1.0-alpha.4, or whose `trigger_momentum_teleport` or `trigger_teleport_relative` teleports did nothing before, carry a name of their own in place of the course ID (`pads` in `build.rs`): recordings made there before are refused, those of every other map stay valid. Maps with triggers that ask for a player's name have another (`names`), and recordings made there before are refused too. All other maps with terrain have a third (`terrain`), because terrain is solid since v0.1.0-alpha.8. Older recordings of those maps stay valid: the checker sees by their name that they are older and replays them on the old ground.

## Send times to a group by yourself

The game has no built-in replay server. If your group has a
board, put a program called `sender` beside `runs/`. After a run with a time is
saved, and once shortly after the start for what is still open, the game runs
`./sender --auto GAME` in that folder. GAME is the running program, for
`--export-run`. Lines `ok TEXT` and `bad TEXT` appear on the screen, others in
the console. Exit code 75 asks to be started again later. The sender should
give itself the lowest priority and go on when the game ends. `run_send 0` in
the console stops it. Maps, settings and recordings cannot name another program,
and scripted sessions (`--frames`, `--replay`, `--shot`, `--views`, `--factory`)
start none.
