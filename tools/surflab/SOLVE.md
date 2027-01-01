# Find a surf line without a recording (Linux experiment)

`solve` starts a supported stage at rest, tries steering choices using native
movement, and independently checks any finish. It needs a pinned BSP and
matching course zones, **not** a demonstration. For the in-game controls,
see [Surf Finder](../../SURF-FINDER.md). It does not train on previous
runs, play the game for you, export a recording, or submit a time.

Build as in [ATLAS.md](ATLAS.md). From the repository root:

```sh
lab=tools/surflab/target/release/surflab
maps=/path/to/maps
"$lab" solve "$maps" surf_garden 1
"$lab" solve "$maps" surf_garden 3 56
```

Stage numbers start at 1. Use 1 for a one-piece main. The optional last
argument is the **beam width**: how many distinct candidate states to keep
per round, from 1 to 96. By default the solver tries 24, then retries from
rest at 56 only if it didn't finish. Supplying a width runs just one search.
A wider search costs more and can make different choices, not necessarily
better ones. The work counters cover all passes; the reported line is from
one pass only.

## Reading the result

* `VERIFIED FINISH` means the whole generated input sequence, including the
  approach before the timer started, was encoded and decoded in memory and
  replayed from the original spawn by the stock checker. Time is measured
  from departure, not from spawn. It is a valid simulated line under these
  rules, **not** a human time or evidence of an optimum.
* `PARTIAL` is a replayed prefix, **not** a completed run. The distance is to
  an estimated target, not remaining path length. A failure to find a route
  is not proof that none exists. Invalid arguments or verification failures
  are errors, unlike a search that exhausted its budget normally.
* `launches` counts starts that departed. `exit_forks` counts sustained ramp
  exits expanded across all search branches, not unique ramps. `search_steps`
  counts native ticks before replay. The remaining observations describe only
  **one** continuously replayed line. Compare its timed contact positions and
  speeds with [surf-find --stage](FINDER.md) on a recorded run.
* Patch flights require eight consecutive ramp ticks at both ends, at least
  three uninterrupted air ticks and different identified patches. The launch
  is the first air tick; the landing is the first tick on the next patch,
  confirmed later. A chain of length two uses the same uninterrupted middle
  ride. A floor, teleport, graze or unresolved endpoint can break the chain.
  Patch numbers are local to the static atlas; a curve can span many patches.

## Search limits

The [atlas](ATLAS.md) supplies launch directions, finite slopes, and possible
successors at actual ramp exits. The search aims at an estimated handover
trigger or final end zone, **never** at a timer value or recorded player
state. Teleports to a later stage can share their destination name with
failure triggers, so this heuristic can point at the wrong room. Curved,
indirect and multi-teleport routes are especially challenging. The native
course, not the aim point or a graph edge, decides success.

The initial bank uses at most 34 headings with four jump timings and up to
200 commands per start. Only one jump pulse is allowed through departure;
landing back on the starting pad rejects a launch. Before reporting a line,
we independently replay the approach with the raw native takeoff signal and
match every player sample against timed replay. Jumps after departure are
unrestricted. Search explores up to 96 rounds of 14 timed ticks
or less, interrupting an action at the first airborne tick after sustained
contact. Each fork restores its own mover, triggers, player and timer. It
keeps different position/velocity cells, balancing forward progress, energy
and lift. A free-flight estimate favours plausible landings on finite slopes;
it ignores obstacles and steering and cannot certify a transfer. Nonterminal
teleports and invalidated stage timers end that branch. The first checked
finish wins; candidate times aren't an exhaustive ranking.

To repeat the optional deterministic from-rest and narrow-beam tests:

```sh
SURFLAB_GARDEN_MAPS="$maps" cargo test --locked --release \
  --manifest-path tools/surflab/Cargo.toml --test solve -- --include-ignored
```
