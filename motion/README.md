# Shared Surf movement

Cargo builds this into its own `OUT_DIR`. `make -C motion` builds a standalone
archive. `mover/` is an unchanged copy; `make -C motion verify`, a part of every
build, checks its file list and hashes. `collision/` is a cut-down copy of the
engine's collision for the six timed maps (see `../NOTICE`): edit it here.
Requires Bash, GNU make, coreutils, findutils, diffutils, binutils,
a Linux C compiler, liblzma with LZMA1EXT and libzip with ZIP-LZMA support.
Link `libmotion.a -llzma -lzip -lm`. Only the motion functions in `bridge.h` are
exported. Use one map and one player, on a single thread. No game search path,
console thread, renderer or filesystem writes are part of this library.

## Inputs and outputs

- `motion_prepare` stages collision from the same BSP bytes used to load the
  scene. Release the bytes after this call. On success, `motion_activate`
  replaces the live world; `motion_discard` instead frees the candidate
  without invalidating the player or snapshots. Both consume the candidate.
  Only one player is simulated. Use these calls on the main thread.
- `motion_init` is the standalone test wrapper taking an absolute path to a pinned *surf_anubis*,
  *surf_boreas*, *surf_demise*, *surf_tensor2*, *surf_garden* or *surf_null* BSP. It checks the length
  and SHA-256 of the bytes it will use **before** entering any FTE loader.
  Another revision, even with the same name, fails.
  `motion_shutdown` releases the map and permits another initialization.
- Call `motion_restart` for the feet position, yaw and eye offset from
  `info_player_start` or a fallback team spawn (one unit lift). Timed courses
  then use their named start destinations. Resets crouch, boosts,
  trigger states, boarding and the teleport counter.
- Start from `motion_defaults`. One command = 15 ms. Change the *frequency*
  of calls for `host_timescale`, not the command length. Supply finite game
  values: movement is in signed command units/s (normally ±450, positive side
  = right, up = rise), yaw and pitch in degrees. The input passes through the
  FTE short-angle representation. Position, velocity and view can be edited
  between commands. Crouch transitions and carried physics are internal.
- `walk` = +speed. Noclip is the mover's own free flight (`Mover_Fly`) with
  the released game's usual weight, 90% of a change of speed in 250 ms.
  +speed doubles flight speed; jump suppresses teleport touch in noclip
  rather than providing lift.
- `boarding` means ramp contact on this tick: a face that leans at least 0.1
  and is no floor. After 80 ms or more without one, `normal` and `incoming`
  describe the first such face and the velocity before impact. They are zero
  on other ticks; `motion_ramp_normal` gives the last current plane. `eye` is
  height relative to the feet, lower under a low ceiling.
- `motion_contacts` reports brush-model IDs for all simultaneous teleport
  contacts at the last step, winner first.
- `motion_save` allocates a tick-boundary slot. `motion_capture` overwrites
  that slot and `motion_load` restores it without allocation. A slot includes
  the mover, player, contacts, pending boosts, delayed events, and trigger
  membership but not immutable map geometry. Slots survive restart; a map
  shutdown invalidates them. Always `motion_forget` each slot exactly once.
  Never serialize them. They are not files or a network format. Save files
  hold a pose only; `motion_pose` resets the mover around it, crouched or not.
  A recorded run has to play again exactly, so it also stores the values that
  `mover.h` says must be kept between ticks (`motion_carried`, `motion_start`). The Rust
  practice layer separately captures timer progress and HUD history.

## Scope and parity

Every playable map uses the same P3046 Surf simulation. `tick.c` owns the
single `Mover_Tick` call, the settings of the released game for Surf, the
collision switches it sets for a player's box, input, noclip and player reports. Only
the collision queries and map-specific effects differ. The `--preview`
renderer camera is not a player and does not use movement physics.

- For Free play, `src/play/surf/body.rs` owns one opaque state per prepared
  map. `motion_local_step` borrows immutable Rust hulls synchronously. It
  never receives a BSP, enters the FTE loader or redirects the active world.
  Restart resets the solver state, pending push and contact history. Source
  brush sweeps use the requested shape, including quarter-hull floor probes;
  liquid contents and ladder flags come from decoded brushes. Terrain and
  selected model platforms remain approximate, one-sided floors. GoldSrc
  uses its compiled standing/crouch clip hulls, so partial-width queries
  use a full hull and there is no liquid or ladder query for that format.
  Linked doors and supported trigger effects remain post-tick, not full I/O.
- For the six reviewed BSP revisions, `adapter.c` owns the native map
  lifetime and snapshots. FTE supplies collision queries, BSP/PHY handling
  and utility code; neither `pm_source.c` nor `pmove.c` is a build input.

Floating point contraction is disabled. See `../NOTICE` for
source pins. Update the mover only as a reviewed upstream set, including its
stamina header and `mover.sha256`, not by patching it in the adapter tree.

Before stripping the release build, run `python3 -B tests/motion_link.py
/path/to/out/motion/libmotion.a target/release/wosnext` from the project root
with the archive from that Cargo build. This checks the pinned input sets,
compiler dependency files, archive members, ABI and linked mover symbols.
It needs no maps. It is a build regression check, not a licence review.

`Cmd.version` selects a collision profile (default 24), not a historical mover.
Legacy v18/v24 recording inputs are diagnostic only. Small arithmetic differences
can change a ramp exit and send playback down a different route. No recorded
position is applied after the initial seed. `tests/clean_repeat.py` checks two
runs of the same inputs; it does **not** replace the historical comparison in
`tests/step1.py`. `tests/motion_flight.c` checks the flight integral and restore.

There is no network, QC VM, prediction, multiplayer, soft-barrier trigger or
alternate hop mode. Stamina is disabled for Surf. Free play stays untimed;
the simulation does not grant access to native practice or the course timer.

The collision/trigger census is per exact pin. Static props count only world
BIH instances with an embedded PHY. Other solids are PM physents in map order.

| Map | Displacement grids | Static props | Other solids | Teleports |
| --- | ---: | ---: | --- | ---: |
| Anubis | 0 | 0 | 29 dynamic props | 255 |
| Boreas | 1,125 | 11 | 1 func_brush, 1 func_button | 21 |
| Demise | 2,040 | 809 | 6 func_brush | 17 |
| Tensor2 | 26 | 29 | 15 func_brush, 1 func_tanktrain | 423 |
| Garden | 70 | 0 | 86 func_brush, 4 func_button | 137 |
| Null | 0 | 17 | 53 func_brush, 1 dynamic prop | 117 |

- The plugin builds brush geometry with its edge bevels, far fixes and
  `VBSP_VPhysSolids`/`VBSP_VPhysAlt` for eligible submodels. A collision-only
  projection of the face records supplies `VBSP_LoadDisplacements` with its
  real surface edges, plane sides and vertex records. World triangles follow
  `VBSP_BuildBIHMain` order, NOHULL masking and rewound-index tagging.
- For static props the reader accepts the compressed sprp v6/v10 layouts here.
  Embedded MDL bounds and PHY files feed FTE triangle and world-space convex
  trees. As in `mod_hl2.c`, if an **existing** PHY is rejected (notably
  Demise firs), the rigid model's embedded VVD/DX90 VTX mesh supplies the
  fallback. A **missing** PHY never gains a hull (`hl2_propcollision_nophy 0`).
  Anubis dynamic scales retain their 1/16 flooring. No disk extraction or
  installed content lookup. Models supplied by another game's mount can
  therefore differ from a server that has those files.
- `triggers.c` tests the command-end player hull against trigger submodels.
  Teleports clear ground. Ordinary exits lift by one unit and snap yaw and
  horizontal velocity direction, leaving vertical velocity intact (Boreas).
  Explicit `VelocityMode 2` then clears XY, positive Z and the carrier (all
  Anubis and Demise teleports and 422 on Tensor2). Tensor2's self-landmark
  seam instead preserves the offset, velocity and angles without a lift.
- The four Anubis output triggers retain start/end/jump touch edges, self-
  disable, delayed re-enable and CS:S `AddOutput basevelocity` payout
  `1 + tick/2`. Tensor2 adds a one-shot basevelocity output, a continuous
  downward `trigger_push` carrier and a mode 0/1 absolute `trigger_setspeed`.
  Boreas `ModifySpeed` multiplies maxspeed (0.9999 or 1) and restores it on
  exit/delays; `nojump` is a target name, not a jump ban. Damage filters,
  non-Battle `trigger_hurt`, fog, audio and fades have no motion effect.
  Garden also uses velocity mode 1 (clear XYZ). Null has default-mode
  teleports and two literal post-touch velocity policies (stop, or keep Z).
  These are data, not script evaluation. Garden's button puzzle, sound,
  mounted-only prop hulls and dynamic entities are not emulated. This is a
  pinned movement subset, not general map I/O or a command parser.
- The bridge does not seed historical internal mover state, outstanding carrier or
  trigger membership. It does not synthesize recorded command boundaries or
  external warps. Touch order uses reverse map order, not a live server's area
  links; at most one teleport is taken per command. Prop order is map order.
  Trigger delays use simulation time, with one outstanding timer per output.
  Simultaneous overlaps, non-default seeds or cvars, and very close delayed
  edges need independent QA against the server.
