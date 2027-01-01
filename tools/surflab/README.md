# SurfLab: offline stage analysis

Where did the run pick up speed? Would a different line still reach the next
ramp? SurfLab reads a completed stage, measures its contacts and tries small
steering changes in the headless movement engine. It prints a report. It does
not modify the recording, write a new one or connect to a server.

**No recording?** Use [solve](SOLVE.md) to search from the stage start. It uses
[the static ramp atlas](ATLAS.md) and verifies any finish by native replay.
These commands also need the atlas build prerequisites (liblzma and libzip).

To **compare recorded lines** instead, use [surf-find](FINDER.md). It accepts
whole runs as well as stages, separates clock gaps from timed sections and
can show the ramp contacts on a selected stage. The commands below still
use one stage from rest.

## Try a run (Linux)

Use the [headless build prerequisites and capture instructions](../../REPLAYS.md).
Supply your own matching BSP, zones and a **single stage captured from rest**.
A main run, a stage extracted from a longer run, or a tape containing a restart
isn't a suitable starting point. Use trusted local files.

From the repository root:

```sh
cargo build --release --locked --manifest-path tools/surflab/Cargo.toml
lab=tools/surflab/target/release/surflab
maps=/path/to/maps
stage=/path/to/stage2.wosc
"$lab" inspect "$maps" "$stage"
"$lab" optimise "$maps" "$stage" 1
```

With a custom `CARGO_TARGET_DIR`, set `lab` to the binary under that directory
instead. This is a separate Cargo package. Neither the desktop build nor the
standalone checker needs SurfLab or Rattle.

### Read the ride table

`inspect` shows one row per observed stretch of at least eight consecutive
contact ticks. A physical ramp can produce multiple rows. Time is in ticks
since departure; horizontal and vertical speeds are in units per second.

* **Air gain** is horizontal speed change between the observed launch and the
  last sample before boarding. `--` means insufficient observations, not zero.
* **Entry** is horizontal speed before contact. **Board e** and **ride e** are
  changes in mechanical energy expressed as equivalent height. A negative value
  alone doesn't establish a mistake: the surface and map events matter.
* **Backturn** measures how much yaw travel was undone during the ride, in
  degrees. **Exit h**, **exit z** and **angle** describe the first sample off
  the ramp. Positive exit angles point up.

### Try alternatives

All commands take `MAPS STAGE.wosc` after the command name. Start with a short
stage: testing a long remaining section from many checkpoints can take time.

| Command | Question |
| --- | --- |
| `compare` | Which lines finish if we favour speed, position, a mixture, corrective steering or a deterministic shuffle? |
| `geometry` | Can we improve boarding by previewing the next contact? |
| `horizon` | Does choosing the first correction with two contacts in view help? |
| `replan` | Is it worth taking another decision on the second approach? |
| `optimise` | Can another pass improve the best verified run? Optional last argument: 1–8 passes, default 3. Stops when a pass finds no improvement. |
| `refine` | Run up to two optimisation passes, then try each contact comparison independently on the same best line. |

Read **finishes** separately from **faster**. A line that stays near the
reference can finish consistently without beating it. The final time is the
best verified result across the strategies tried, including the controls, not
necessarily the result of the last row. `--` in a time column means that no
trial finished. The search is local; a miss doesn't prove a route impossible,
and a better time isn't proof of optimality or a human performance.

## How the comparisons work

SurfLab first checks the entire tape. It restores both movement and course
state at up to 48 windows after the clock starts. Each first edit changes yaw
in two 12-tick stretches. The comparison gives each strategy the same number
of continuation slots per window (at most 24), not equal CPU time. A trial
can finish, invalidate the attempt or run out of time. Uncut trials hold the
last command for up to 30 extra ticks. `optimise` also tries realigning the
remaining commands after an early or late contact. It stops trials that can
no longer strictly beat the reference.

Contact comparisons start steering 12 ticks before a measured landing. The
preview uses the actual movement simulation, without the timer observer.
Matching uses the slope normal, player posture, foot position and timing.
It approximates the same part of a ramp, not a unique map face. Ambiguous
reference contacts and unsuitable pairs are skipped. For each selected parent,
the original continuation and up to two corrections compete. The preview
choices are fixed before trying the full remaining run.

`replan` compares three rows with identical first choices:

* `Horizon` keeps the remaining reference controls after the first correction.
* `SecondShuffle` tries a deterministic shuffled choice at the next approach.
* `Replan` takes a new movement snapshot there, tests possible corrections
  (including doing nothing) and selects using the second landing forecast.

`hits` and `next_hits` count matching contacts. `wins` and `losses` compare
the best time per parent with `Blind`, which tries predetermined corrections.
`rescued` counts parents where the unchanged continuation failed but a repair
finished. `preview_steps` and `replan_steps` are extra work beyond the shared
prefix and per-strategy continuation counts. Identical continuations can share
a simulation. Counts aren't independent samples or wall-clock benchmarks.

Each improving input stream must replay from the start in the stock checker
library before it can become the next reference. No player position is patched.
A stage with no useful contact windows can still be inspected.

## Tests

```sh
cargo test --locked --manifest-path tools/surflab/Cargo.toml
```

The optional integration test needs absolute paths to a local stage with two
matching, non-overlapping contact windows (centres 24–180 ticks apart):

```sh
SURFLAB_MAPS="$maps" SURFLAB_STAGE="$stage" \
  cargo test --release --locked --manifest-path tools/surflab/Cargo.toml \
  --test replay -- --ignored
```

The [optional Rattle suite](../../verification/rattle/README.md#surflab) checks
the integer cutoff and observation-window decisions, not the physics or search
quality.

### Landing forecast checks

The offline finder indexes large ramp faces by three axis slabs. A candidate is kept only after the original closed-box test; the resulting faces are scored in their original order. This index changes search cost, not physics, verification, or the beam budget. Rust tests compare against a linear scan at boundaries and at the atlas cap. `landing` in the optional Rattle suite checks axis separation, row bounds, exact interior rows and high-end clamping. It does not prove floating-point physics or a route.

To compare against the independent parallel Goose scan, run from the repository root with the optional Goose compiler (see `tests/loader/README.md`):

```sh
goose build --cc clang tools/surflab/tests/landing.goose -o landing-oracle
SURFLAB_LANDING_ORACLE="$PWD/landing-oracle" GOOSE_THREADS=4 cargo test --release --locked --manifest-path tools/surflab/Cargo.toml --bin surflab goose_landing_oracle -- --ignored
```

The oracle uses only synthetic input over stdin/stdout. No helper or compiler is needed during play or ordinary solves.
