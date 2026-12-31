# World of Surf Next

## Build (Linux)

You need Git, Rust, GCC, Make, binutils, `glslc`, and the development packages of SDL3, FreeType, libzip, liblzma, zstd and zlib.

```sh
git clone https://github.com/ProtoAus/WOS-Next.git
cd WOS-Next
cargo build --release
```

Put `.bsp` maps in `maps/`, then run `./wosnext`.

## Optional practice rooms (Linux)

[Set up an invitation-only room](rooms/README.md) on one machine or a private
IPv4 LAN. In `surf_anubis --practice`, invited players can see one another's
movement and chat. Use `leave` in the console to go offline. The default game
and replay checker do not include the room transport. Rooms do not verify or
submit runs.

Separately, an [invitation-only live run test](rooms/README.md#live-run-test-linux)
can share movement inputs for one Anubis main attempt with a trusted operator.
It needs a different invitation and an explicit build option. There is no
public leaderboard or automatic submission.

## Local replay experiment: main and standalone stages (Linux)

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

To try one stage, build the desktop as above. Use a new `.wosc` path and run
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

### Send times to a group by yourself

The game sends no recordings and knows no server for them. If your group has a
board, put a program called `sender` beside `runs/`. After a run with a time is
saved, and once shortly after the start for what is still open, the game runs
`./sender --auto GAME` in that folder. GAME is the running program, for
`--export-run`. Lines `ok TEXT` and `bad TEXT` appear on the screen, others in
the console. Exit code 75 asks to be started again later. The sender should
give itself the lowest priority and go on when the game ends. `run_send 0` in
the console stops it. Maps, settings and recordings cannot name another program,
and scripted sessions (`--frames`, `--replay`, `--shot`, `--views`, `--factory`)
start none.

## Licence

GPL, version 2 or later: [LICENSE](LICENSE). Parts from other projects and what to include with a download: [NOTICE](NOTICE). Not affiliated with Valve.
