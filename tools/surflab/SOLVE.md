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
per round, from 1 to 96. **Omit the width for adaptive search.** Supply a
width to reproduce a single fixed-width, first-finish search without recovery
or polishing. A wider beam costs more and isn't necessarily better.
The same automatic search runs for individual stages in the desktop Finder
(e.g. `surfline 2`); its separate Main and Bonus itineraries keep their
own search budgets and never rewind a later leg into an earlier leg.

The automatic first pass normally uses the same 24 winners as `solve ... 24`.
For successive thin, aligned reset rings it tries 56 first, then 24 if needed.
The rings' centres are steering hints; a ballistic miss estimate and a
separate high-exit lane preserve alternatives before each opening. A trigger
box alone never establishes a safe crossing. At spaced decisions the 24-wide
pass also saves up to six groups of eight unused alternatives.
The reserves favour distinct ramp sequences (the last two identified exits),
horizontal corridors, elevations and headings.
If the line dies the solver restores those actual mover, trigger and timer
snapshots, preferring decisions roughly seven rounds before the failure.
It keeps 20 branches while making progress, 40 at ramp exits or a short stall,
and 64 after sustained stalls or heavy losses. Up to a third of those slots
favour distinct corridors. Recovery is limited to 48 rounds and 110,000 extra
search ticks. When the usual 24-wide beam fails, the width-56 search also
runs, even if recovery found a finish. The fastest checked finish wins. If
there is none, prefer actual timer progress, then distance to the current
goal. The timer, not proximity, advances the aim to the next checkpoint;
reserves from earlier legs are dropped. No paths are spliced.

After selecting a verified finish the solver tries short steering edits at up
to twelve points, working backwards. It never changes a command through
clock departure. A second, finer pass runs only after an improvement. This
uses up to 42,000 additional search ticks, excluding checker replays. Only a
strictly shorter finish that passes the same from-rest checker replaces the
best line. The viewer shows the final replay and only one terminal result.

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
  counts search and edit simulation ticks (not independent checker replays).
  `recovered_forks` counts restarted groups, not individual moves. A nonzero
  `recovered_ticks` is a verified recovery finish, even if the fallback won.
  `peak_width` and `peak_corridors` describe recovery only. `recovery_steps`
  and `refinement_steps` break out the two extra budgets. `ticks_saved` is
  measured against the best checked finish before steering edits.
  The remaining observations describe **one** continuously replayed line.
  Compare its timed contact positions and
  speeds with [surf-find --stage](FINDER.md) on a recorded run.
* Patch flights require eight consecutive ramp ticks at both ends, at least
  three uninterrupted air ticks and different identified patches. The launch
  is the first air tick; the landing is the first tick on the next patch,
  confirmed later. A chain of length two uses the same uninterrupted middle
  ride. A floor, teleport, graze or unresolved endpoint can break the chain.
  Patch numbers are local to the static atlas; a curve can span many patches.

## Desktop local maps

F6 keeps the reviewed solver above for the six pinned courses. On local BSPs
it uses `src/play/finder/local` in a separate process. That worker checks the
BSP and optional timer against the playing game, branches the local mover and
its trigger state, and replays the chosen commands from a fresh placement
through the game before showing a final line. It exports no commands.

Local search keeps 48 different position/velocity cells per 16-tick round.
Some compete on launch direction, energy, ramp contact, lift or estimated
flight range. A timed retry varies exit turns, probes for sloped landings
and protects different approach headings.
The timer chooses the next stage, ordered checkpoint or finish. Nearby
alternatives are scored separately per rider. Tall, thin teleport triggers
can stand in for a far-away next stage if their destinations fall in its
start. These are hints, never evidence of progress. A pad that overlaps
another track's earlier start can produce a partial only. Free play without
a clock explores from spawn. The caps are 288 rounds per pass (48 untimed),
32 rounds without improvement and a shared 55-second budget for both timed
passes. A failed route may need
a longer run, a different approach or a map-specific trigger the mover
cannot yet model. Local results never enter the public upload pipeline.

For a local coverage check in a disposable desktop checkout with `maps/`,
run the ignored `play::finder::local::tests::installed` desktop test with
`WOS_GUIDE_AUDIT=1` under the game lock. It validates the first preview per
local route, not the finish. Omit that variable and set `WOS_GUIDE_CASES` to
comma-separated map names plus `WOS_GUIDE_ROUTE=main`, `1` or `b1` for
full searches. The native CLI and its map list are unchanged.

## Desktop memory and headless checks

The desktop executable can run the same job without opening a window. Use the
standard build, with maps and zones in its usual locations. In a disposable
installation, for example:

```sh
export WOS_SURFLAB_DIR="$(mktemp -d)"
game=target/release/wosnext
"$game" --surf-search deep surf_garden main
"$game" --surf-search load surf_garden main
"$game" --surf-search deep surf_colin_blaster_69000 main
"$game" --surf-search load surf_colin_blaster_69000 main
"$game" --surf-search find surf_garden 7
"$game" --surf-search load surf_garden 7
"$game" --surf-search resume surf_garden 7
"$game" --surf-search find surf_sandtrap2 b4
"$game" --surf-search resume surf_sandtrap2 b4
"$game" --surf-search forget surf_sandtrap2 b4
```

`cold` is the no-memory control; `find` uses the cold search but offers a
verified timed line or replayed timed partial for local storage. The report
includes the terminal status, last stop reason, simulation steps, last round,
credit on the route, alternate approaches, prefixes reused and wall time.
`load` makes no steering decisions. A missing or divergent incumbent is an
error; no silent retraining or posting. `resume` can extend a previous window
up to a bounded total of 18,432 samples, not unlimited time. The local worker
reserves some budget for cold exploration. The reviewed solver replays a
forward group and a separate earlier group so score alone won't immediately
eliminate an upstream branch. Alternative arrivals are only used after replay.

Storage is separate from the preview stream. The child is not responsible for
writing saves. Its supervisor accepts one terminal batch, checks its command
result and successful exit, then commits under a writer lock via atomic rename.
The display-only `.rec` format and ordinary run files are not resumable.
See [the design and audit](TRAINING.md).

## Deep and Quick

`deep` uses the fresh-save transaction and the same acceptance replay as
`find`. **It does not consume previous guides.** The desktop supervisor sets
its private worker flag only for this request. Its hard deadline is fifteen
minutes instead of 90 seconds; a user can cancel earlier. The 18,432 sample
limit is unchanged and no planner can skip the final replay.

Deep plans before it steers:

* `src/labroute.rs` fills a coarse grid of the space a player fits through,
  from the next gate back to the rider: distance to go, with a toll on climbing,
  on flying with nothing below and on walking. Nothing in it is map-specific.
  `local/route.rs` binds it to the mover's collision and plans the following
  legs on a few threads while the search is still on the current one. A plan is
  only a hint. The course clock decides what counts.
* `local/guided.rs` takes one leg at a time: the Quick and older Deep moves
  first, then a beam along the plan, then an archive that keeps the best rider
  for every place and speed (`archive.rs`). A leg that stays stuck sends the
  search back to the leg before it. When a planned attempt fails, the *relay*
  starts short beams from the most energetic riders of every stretch, which
  would be crowded out next to slower riders further along. Lines that nearly
  arrive are varied and spliced (`polish.rs`, `adapt.rs`).
* On timed local maps this runs for up to 570 seconds and 1.2 billion steps on
  half of the cores, at most eight, then the older Deep passes get the rest. The
  result depends on steps, not on speed, unless the time runs out first.
* On reviewed maps the exact native mover is about 50 times slower. The
  supervisor therefore runs the local worker first, as a *scout*
  (`WOS_LAB_SCOUT`, at most 390 seconds), and hands its commands and path to
  the native worker. That one rides along the path with its own steering
  (`solve/follow.rs`), going back with more riders wherever it loses it. Every
  tick of the result is the native mover's and passes the usual checker. If the
  path leads nowhere, the search described below still runs, with 3 million
  steps kept aside for it.
* A scout has terrain as the native mover has it, triangle by triangle as a
  slab with all edge planes. In play, local maps treat terrain as one-sided
  floors. Without this a scout flies through rock that the native rider hits.

Set `WOS_LAB_TRACE=1` with `--surf-search` for one line per attempt.

The older passes:

* On reviewed staged courses, `solve/deep.rs` advances on actual handovers,
  preserves moving arrivals, and tries a direct approach, a carve and a
  higher exit from an earlier approach. The target changes at real timer
  boundaries. Reviewed bonuses and single-stage courses keep their usual
  planner.
* On timed local routes, `src/play/finder/local/deep.rs` builds a new beam
  from each live handover. In the adaptive retry it fits a short coast,
  carve and release to distinct good continuations from the **same** state.
  A fresh exploration pass is always available; it never fits across starts.
  The motion model has no map-specific presets. Free play keeps the original
  unaudited practice mode.
* Both planners propose actual movement inputs through `src/labsteer.rs`.
  A side wish rotates the quantized command yaw a quarter turn and changes
  the movement axis. Commands on disk are never translated on load. Camera
  smoothing is separate from both command generation and verification.

## Quick search limits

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
unrestricted. Search explores up to 288 rounds of 14 timed ticks
or less, interrupting an action at the first airborne tick after sustained
contact. Each fork restores its own mover, triggers, player and timer. It
keeps different position/velocity cells, balancing forward progress, energy
and lift. A free-flight estimate favours plausible landings on finite slopes;
it ignores obstacles and steering and cannot certify a transfer. Nonterminal
teleports and invalidated stage timers end that branch. Even after refinement,
candidate times aren't an exhaustive ranking.

To repeat the optional deterministic from-rest, narrow-beam, recovery and
verified replay tests (the latter includes a paced `show` run):

```sh
SURFLAB_GARDEN_MAPS="$maps" cargo test --locked --release \
  --manifest-path tools/surflab/Cargo.toml --test solve --test adaptive -- --include-ignored --test-threads=1
```
