# World of Surf Next

## Build on Linux

Install Git, current stable Rust and Cargo, GCC, GNU Make, binutils, `glslc`, and the development packages for SDL3, FreeType, libzip, liblzma, zstd and zlib.

From the repository root, prepare the pinned collision sources once and build:

```sh
# Skip the clone if an existing local Git repository contains patch-3040.
git clone --no-checkout --depth 1 --branch patch-3040 https://github.com/ProtoAus/ftequakers.git .local/fte-donor
tools/prepare-collision.sh .local/fte-donor
./wosnext --build
```

The offline preparation script reads Git objects at `6530f74b6` without checking out the engine. Only the files in `motion/collision.sha256` go into `.local/fte-collision/`. If you already have the prepared subset, use `make -C motion verify`. The standalone P3042 Surf mover is included in `motion/mover/`. See [motion](motion/README.md) for the build boundary and [NOTICE](NOTICE) for source and licence details. Rebuild after switching from a previous version.

Output: `target/release/wosnext`. Run without arguments for the local map picker, or put a trusted BSP in `maps/` and pass its name. Unprofiled Source BSPs default to untimed **Free play**, regardless of filename. Use **R** to restart or **V** to toggle noclip. `--preview` explicitly selects free flight.

**Movement:** Every playable map uses the same P3042 Surf solver. Free play supplies collision from the Rust map reader. The six reviewed BSP revisions keep FTE collision and their existing practice features. Those checks protect the native loader, not access to movement physics. Differences in map geometry, props and trigger support can still affect a run.

**Recordings:** `--trace` and `--replay` accept legacy v18/v24 inputs for diagnosis, not verification. The new mover can follow a different route even with identical input. There is no legacy solver fallback.

## Licence

Copyright (C) 2026 ProtoAus and contributors. World of Surf Next is free software under the GNU General Public License, version 2 or (at your option) any later version. See [LICENSE](LICENSE), and [NOTICE](NOTICE) for the parts that come from other projects.

This is an independent project. It is not affiliated with, endorsed by or sponsored by Valve Corporation. Source, Steam and Counter-Strike are trademarks of Valve Corporation. The repository holds no Valve source files and no game content; maps and installed game files are read from your own computer.

The three embedded typefaces are licensed separately under the [SIL Open Font License](assets/fonts/FONTS.md). Before you share a built program, run `tools/licenses.sh <package folder>`: it adds the licence texts that must go with it. The GPL also asks you to offer the matching source.
