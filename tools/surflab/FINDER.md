# Find a line to practise

`surf-find` answers two different questions: which recording has the fastest
timed stage, and where did one **continuous stretch** of another full run save
the most time? A slower overall run can still contain that stretch. The tool
replays the supplied recordings in the headless checker; it does not generate
inputs, write a recording, contact a server or discover routes from a bare BSP.

If you have no recordings, [solve](SOLVE.md) searches from rest and prints
landmarks in the same format. See [atlas prerequisites](ATLAS.md) for the
additional build dependencies of the full SurfLab package.

## Run it (Linux)

Use the [checker build prerequisites and recording instructions](../../REPLAYS.md).
From the repository root:

```sh
cargo build --release --locked --manifest-path tools/surflab/Cargo.toml
findline=tools/surflab/target/release/surf-find
maps=/path/to/maps
"$findline" "$maps" first.wosc second.wosc
"$findline" --stage 2 "$maps" first.wosc second.wosc stage2.wosc
```

Use trusted local files: matching BSP and zones, 1–32 recordings of **one**
supported map, at most 60,000 commands each. With `CARGO_TARGET_DIR`, adjust
the executable path. The report uses `#1`, `#2`, … in argument order **after**
`MAPS`. A bad recording or mismatched map stops the entire comparison before
printing a ranking. The checker verifies movement and clocks, not authorship.

## Reading the report

* The **reference** is the first main with complete, positive stage clocks,
  not necessarily the fastest. The **main** result requires a real finish. A
  main without usable splits still counts as a finish. On a linear map only
  main times are shown.
* Each main interval begins at the previous split (zero for stage one). If
  the main advances 120 ticks but the stage timer records 100 ticks, the gap
  is 20 ticks, or 0.300 seconds. Holds and retries can both contribute; this
  isn't necessarily time you could save.
* **Study** compares every other eligible main with the reference. It names
  the largest positive gain between the same two stage boundaries, including
  gaps, and gives both main-clock ranges. Ties favour fewer stages, an earlier
  start, then earlier input order. Each pair takes one scan: a prefix with no
  gain can be discarded, since keeping it can only hurt the next comparison
  or make the stretch longer. Nothing is spliced together.
* Each stage has separate winners for **in main** (stage clock only), **from
  rest** (dedicated stage), and **prior context** (a recording with a lead-in,
  possibly other stages or restarts). Only the terminal result from a context
  tape is ranked; contextual mains have their own category too. A dash means
  no eligible result. Tied times keep the first recording.
* `--stage N` shows the winning line in each stage category. The inclusive
  sample range is zero-based in the original tape, from timed departure through
  finish. Ride times are relative to that departure. Each row shows the first
  contact and first sample off the ramp, rounded positions, and horizontal
  speeds just before contact and on exit. As in [SurfLab](README.md), only
  complete rides of at least eight contact ticks without intervening teleports
  are shown. These are observations, not unique ramp IDs or a suggested route.

## Checks

Normal `cargo test --locked --manifest-path tools/surflab/Cargo.toml` includes
an exhaustive comparison of all pairs of five-stage courses with one to three
ticks per stage. For a local main with all splits and a matching from-rest stage:

```sh
SURFLAB_MAPS="$maps" SURFLAB_MAIN=/path/to/main.wosc SURFLAB_STAGE=/path/to/stage.wosc \
  cargo test --locked --release --manifest-path tools/surflab/Cargo.toml --test finder -- --ignored
```

For an independent exhaustive interval search, use the [pinned Goose compiler
and native Clang backend](../../tests/loader/README.md#isolated-goose-vs-rust-kernel):

```sh
mkdir -p target/finder
goose build --cc clang tools/surflab/tests/finder.goose -o target/finder/oracle
SURFLAB_GOOSE_ORACLE="$PWD/target/finder/oracle" cargo test --locked --release \
  --manifest-path tools/surflab/Cargo.toml --bin surf-find goose_checks_each_stretch -- --ignored
```

The optional test passes only synthetic cumulative tick pairs to Goose and
compares the selected boundaries and gain, including ties and unsigned limits.
See also the [optional Rattle `finder` suite](../../verification/rattle/README.md#surflab)
for the underlying interval arithmetic. Neither tool is a runtime dependency.
