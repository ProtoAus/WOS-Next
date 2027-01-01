# SurfLab: static collision atlas (experimental, Linux)

Run these commands from the repository root with your own matching timed maps.
This prototype uses the native checker and the existing `io.c` decoder, so also
install liblzma and libzip development files. It does not build a renderer.

```sh
cargo build --offline --locked --release --manifest-path tools/surflab/Cargo.toml
lab=tools/surflab/target/release/surflab
maps=/path/to/maps
"$lab" atlas "$maps" surf_garden
"$lab" atlas "$maps" surf_garden 0
"$lab" path "$maps" surf_garden 0 1
"$lab" discover "$maps" surf_garden 1
```

`atlas` needs only the BSP. The optional number selects a patch. `path` finds
a directed chain with the fewest graph edges between two patch IDs, if one
exists. Neither requires a recording, nor proves that a player can travel
the proposed line. Patch numbers are local to this map build and extractor.

`discover` uses the BSP, matching course zones and a stage number (1 for a
single-route map). It generates short attempts from the actual start using
no replay input. Each controller tries 16 initial goals and four control
variants, at most 240 movement commands per trial. The timer has to start
before a contact can count. A goal without a known patch uses a fallback
heading. It replays every successful landing trial from rest and checks the
trajectory and patch sequence. A route completion would also need a full
input replay through the stock checker. There is no recording export.

* `Fan` explores fixed headings. `Nearby` aims at nearby face groups. `Graph`
  weights area, facing, height and heading. `Approach` chooses a point near
  the finite edge, adjusts heading in flight and varies jump timing. `Hybrid`
  starts like `Approach` but switches to proximity once it has a landing.
  These are controller packages, not an isolated test of a single variable.
* `landed` means at least eight consecutive observed airborne ramp contacts
  with a locally identifiable entry. `intended` counts first landings on the
  requested patch. `multi` counts attempts with multiple distinct landing
  events; a ground touch or a short contact may intervene.
* `flights` is stricter: two qualifying contacts, a distinct exit/entry patch,
  at least three uninterrupted air ticks and no intervening ground, teleport or
  brief contact. `edges` counts distinct observed directed flights for this
  controller in this stage, **not** hypothetical graph links. Different
  trajectories through two nearby facets need not be different physical ramps.
* `finishes` is the only count of completed routes. Each trial is short and
  stops on a teleport after the clock starts. This is not a complete solver.

To continue through actual exits, use [`solve`](SOLVE.md). It expands a beam
of native snapshots beyond the short discovery trials and audits one continuous
replay, not a chain assembled from several trials.

## Compare against existing local stages

```sh
"$lab" trace "$maps" /path/to/stage.wosc
"$lab" explore "$maps" /path/to/stage.wosc
```

`trace` builds the atlas before running the recording. It labels every reported
ride against the entire inventory. A patch needs a strict majority of ticks
for a whole-ride label; curved rides can cross many patches. Entry and exit
use two consecutive local votes among the nearest four samples. Previous
endpoints, graph predictions and future control inputs never decide a label.
An observation is an end-of-tick hull position and the mover's reported last
ramp normal, not an exact face ID. Repeated adjacent events are not independent.

The report lists top-1/4/8 recall for a deterministic shuffle, proximity,
static surface scoring and a gravity-only prediction with observed launch
state. The last is **not** map-only and ignores future turning and obstacles.
`opportunities` counts adjacent reported rides. We exclude ground, teleports
and intervening contacts, then report unknown and same-node transitions rather
than inventing links. `distinct` counts usable transfers with two different
assigned endpoints; `unique` deduplicates those directed pairs within this
run only. Candidate lists have at most eight proposals, not all reachable
patches. A missing prediction isn't evidence of impossibility.

`explore` starts from real exit snapshots, not from rest. It replaces the
remaining controls with a small deterministic bank of up to 128 commands and
measures the first sustained landing. It never uses later reference input to
choose a direction. Successful short continuations are replayed from the same
snapshot. These results do not imply a full finish or new map route.

## Representation and limits

Only exact pinned VBSP20 data is accepted. World brushes are found through
model 0's BSP tree. Use solid, window, grate and player-clip contents from the
timed loader. Clip upward steep faces against the non-bevel half-spaces of
their own brush. Bevels constrain swept hulls, not the original visible face.
Combine compatible edge-touching faces; match bottom-centre positions with
the square hull's plane support offset and finite polygon bounds. World-only
extraction excludes props, displacements, entity brushes, moving platforms,
boosters, portals and dynamic obstacles. A patch may be buried or unusable.
The native movement trials, not this approximation, decide what was achieved.

`atlas`, `path`, `trace`, `explore` and `discover` are offline text reports.
They do not install maps, alter recordings or connect to a service.
