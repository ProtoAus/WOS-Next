# Surf trial — offline practice

From the top of the Linux checkout, with the [desktop prerequisites](../../README.md#build-on-linux) and GNU `patch`:

```sh
./wosnext --surf-trial surf_anubis
```

Use one name only: `surf_anubis` (default), `surf_boreas`, `surf_demise`, `surf_garden`, `surf_null` or `surf_tensor2`. Install the reviewed map revision first. There are no downloads in the trial. For timed starts install the matching `maps/zones/local/<name>.json`. The trial uses factory controls and displays **Surf trial / Offline practice**. Restart the executable to change maps. Start `./wosnext` normally for the original controls, movement, recordings and online play.

This is an experiment, **not** a new ranked ruleset or an exact simulator of another game. It combines full-precision steering yaw, flat-ledge support checks, ramp contact ordering, prop sweep changes, movement-time scaling and drop teleport handling. Try grazing a flat lip without jumping, a deliberate landing, a jump, changing ramps, and a stage teleport. Some prop seams still produce different routes. Don't use this executable to grade runs.

## Why a separate build?

The normal movement sources name the [replay contract](../../REPLAYS.md). Even an unused change to those sources changes its ID. This package makes a copy under its own Cargo `OUT_DIR`, applies two local overlays and builds a desktop without rooms, web or checker features. No overlay is applied to the checkout. Only this executable issues the trial movement command; it starts offline, doesn't record course runs and forces both clocks to practice. The regular desktop, rooms and standalone checkers still compile `motion/` directly. Do not replace that directory with the generated one.

- `mover.patch` updates the copied mover and its manifest to the matching sources from [ProtoAus/ftequakers `5651a50c8`](https://github.com/ProtoAus/ftequakers/commit/5651a50c82dcbfe3a34018718cd8390496b1b0d2) (including the P3075 flat-ledge rule). Same GPL terms and notices as in [NOTICE](../../NOTICE).
- `contacts.patch` adapts Next's native collision, command and trigger handling for the experiment. The extra drop state belongs to full snapshots, not the 14-field cold-start seed.
- Both overlays are `git diff --full-index -U0` against the standard tree. `prepare.py` checks both sides of each change and stops on source drift; Make independently checks `mover.sha256`. When updating, diff a fresh private copy, not a build directory containing generated files. Keep input samples, maps and recordings out of the patches.

## Checks

From the repository root, with the six reviewed maps and local zones installed:

```sh
cargo test --manifest-path tools/surf-trial/Cargo.toml --target-dir target --offline --locked \
  --bin wosnext-surf-trial trial_ -- --include-ignored --test-threads=1

# Standalone interval, ledge, command and snapshot checks (requires only Garden).
d=$(mktemp -d)
python3 -IB tools/surf-trial/prepare.py "$d/source"
make -C "$d/source/motion" OUT="$d/obj"
cc -O2 -std=c11 -ffp-contract=off -I"$d/source" tools/surf-trial/test.c \
  "$d/obj/libmotion.a" -llzma -lzip -lm -o "$d/test"
"$d/test" "$PWD/maps/surf_garden.bsp"
```

These checks exercise the desktop tick, ordinary and late ledge landings, intentional jumps, steering smaller than one short-angle step, prop intervals, drop-state release and snapshot restore. They are not evidence of whole-map equivalence. Run the standard desktop and checker tests separately.
