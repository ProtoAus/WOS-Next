# Enhanced Surf movement — offline practice

From the top of the Linux checkout, with the [desktop prerequisites](../../README.md#build-on-linux) and GNU `patch`:

```sh
./wosnext --practice surf_anubis
```

Install a reviewed revision of `surf_anubis` (default), `surf_boreas`, `surf_demise`, `surf_garden`, `surf_null` or `surf_tensor2`. For timed starts install the matching `maps/zones/local/<name>.json`. Press Esc to change maps. Both launch and map changes check the BSP; an unrecognized revision cannot use this mode. There are no downloads.

- A plain `--practice` launch (optional map name or `--map NAME`, optional `--offline`) uses enhanced movement and your local controls. The **Enhanced practice** banner means no recordings, leaderboard submissions or disk saves. You can rewind and use temporary saves until you leave the map. `./wosnext --surf-trial [name]` still starts with factory controls.
- Put `--standard` first to opt out: `./wosnext --standard --offline --practice surf_demise`. Use this for persistent saves, recordings and SurfLab route searches.
- Ordinary launches, `--offline` alone and sessions with additional options (e.g. capture, scripts or rooms) keep the standard desktop. The launcher chooses the executable; directly launching the regular Cargo binary does not switch movement.

This is an experiment, **not** a new ranked ruleset or an exact simulator of another game. It combines full-precision steering yaw, flat-ledge support checks, ramp contact ordering, prop sweep changes, movement-time scaling and drop teleport handling. Try grazing a flat lip without jumping, a deliberate landing, a jump, changing ramps, and a stage teleport. Small differences in starting position can still change which ramp catches the player. Don't use this executable to grade runs.

## Why a separate build?

The normal movement sources name the [replay contract](../../REPLAYS.md). Even an unused change to those sources changes its ID. This package makes a copy under its own Cargo `OUT_DIR`, applies three local overlays and builds a desktop without rooms, web or checker features. No overlay is applied to the checkout. Only this executable issues the trial movement command; it starts offline, doesn't record course runs and forces both clocks to practice. The regular desktop, rooms and standalone checkers still compile `motion/` directly. Do not replace that directory with the generated one.

- `mover.patch` updates the copied mover and its manifest to the matching sources from [ProtoAus/ftequakers `5651a50c8`](https://github.com/ProtoAus/ftequakers/commit/5651a50c82dcbfe3a34018718cd8390496b1b0d2) (including the P3075 flat-ledge rule). Same GPL terms and notices as in [NOTICE](../../NOTICE).
- `contacts.patch` adapts Next's native collision, command and trigger handling for the experiment. The extra drop state belongs to full snapshots, not the 14-field cold-start seed.
- `practice.patch` applies on top of those changes. It normalizes float view axes, removes residual inward velocity after deflection and tests whether another piece of the same prop supports an apparent ramp exit.
- The overlays use `git diff --full-index -U0` against their respective inputs. `prepare.py` checks both sides of each change and stops on source drift; Make independently checks `mover.sha256`. When updating, diff a fresh private copy, not a build directory containing generated files. Keep input samples, maps and recordings out of the patches.

## Checks

From the repository root, with the six reviewed maps and local zones installed:

```sh
python3 -IB tools/surf-trial/launcher.py
cargo test --manifest-path tools/surf-trial/Cargo.toml --target-dir target --offline --locked \
  --bin wosnext-surf-trial -- trial_ console::picker:: --include-ignored --test-threads=1

# Standalone interval, ledge, command and snapshot checks (requires only Garden).
d=$(mktemp -d)
python3 -IB tools/surf-trial/prepare.py "$d/source"
cc -I"$d/source" -I"$d/source/motion" -I"$d/source/motion/collision" \
  -DFTE_TLS=__thread -DSERVERONLY -O2 -std=gnu11 -ffunction-sections -fdata-sections \
  -fno-strict-aliasing -ffp-contract=off tools/surf-trial/seams.c -Wl,--gc-sections -lm -o "$d/seams"
"$d/seams"
make -C "$d/source/motion" OUT="$d/obj"
cc -O2 -std=c11 -ffp-contract=off -I"$d/source" tools/surf-trial/test.c \
  "$d/obj/libmotion.a" -llzma -lzip -lm -o "$d/test"
"$d/test" "$PWD/maps/surf_garden.bsp"
```

These checks exercise the desktop tick, ordinary and late ledge landings, intentional jumps, steering smaller than one short-angle step, prop intervals, drop-state release and snapshot restore. They are not evidence of whole-map equivalence. Run the standard desktop and checker tests separately.
