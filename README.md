# World of Surf Next

## Build (Linux)

You need Git, Rust, GCC, Make, binutils, `glslc`, and the development packages of SDL3, FreeType, libzip, liblzma, zstd and zlib.

```sh
git clone https://github.com/ProtoAus/WOS-Next.git
cd WOS-Next
cargo build --release
```

Put `.bsp` maps in `maps/`, then run `./wosnext`.

## Local replay experiment: main and standalone stages (Linux)

The desktop and `wos-check` use the same native player step and course timer.
The checker needs Rust, GCC, Make, binutils, libzip and liblzma development
files, but no display, game installation, graphics compiler or account.

```sh
cargo build --release --locked --no-default-features --features checker
./target/release/wos-check --bench /path/to/maps
```

Supply your own matching `surf_anubis.bsp` and `zones/local/surf_anubis.json`
under that maps directory. `--bench` measures map load and a repeatable 8,000-tick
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
./target/release/wosnext --export-run runs/surf_anubis/NAME.run run.wosc
./target/release/wos-check maps run.wosc
```

The new file holds only the commands that led to the finish, from the last
restart on, in one unbroken line. It is written only if that line, flown in one
go, gives the recorded run tick for tick. The command prints the route, the
ticks and the number of parts the run was flown in. That number is a label, the
checker does not prove it. It refuses a run that does not begin at a restart
(or more than about ten minutes after one), one where the map sent you back to
the start since, one with a stage retry inside, and one from another movement.

The 60,000-command limit includes time before departure (15 minutes per try).
These opt-in developer fixtures contain movement and view commands and are
separate from the regular practice recorder and `.run` saves. Keep them private.
Version 2 includes the route and does not read earlier experimental tapes.
For diagnosis `wos-check --trace maps stage2.wosc` also prints the tick trace.
`wos-check --bench maps stage2.wosc` requires a valid finish, then times nine
warm replays of the same decoded file. It counts all commands including the
start-box run-up. Load time is reported separately; file I/O and decoding are
not part of the replay measurement.
A successful replay means the local simulation matched the claimed finish,
**not** that somebody played live, or that the run is ranked. No data is sent.

## Licence

GPL, version 2 or later: [LICENSE](LICENSE). Parts from other projects and what to include with a download: [NOTICE](NOTICE). Not affiliated with Valve.
