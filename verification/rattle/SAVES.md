# Practice saves and the input clock

These are developer checks, not game or server dependencies. Use the pinned local tools in [README.md](README.md). From the repository root:

```sh
cargo test --locked --offline --bin wosnext -- --test-threads=1 play::record::tests:: play::saves::tests:: input::tests::
python3 -B verification/rattle/verify.py --rattle /path/to/rattle --source /path/to/source.tar.gz saves
python3 -B verification/rattle/verify.py --rattle /path/to/rattle --source /path/to/source.tar.gz clock
```

## Save and retry

A practice save names one of two recording files. The background writer stages the other file, syncs the recording, replaces the save, syncs the directory and only then retires the old file. A failed write can land on either side of the rename. The writer tracks the last published header for each entry, independently of outstanding requests or receipts. A different file taking that name is not permission to replace or delete it.

`saves.py` extracts the native slot selector and checks for expected ordering in the Rust source. The second proof models an overwrite starting from a valid, durable pair. It treats a staged tape as a new identity even if size and duration match. If the final sync is interrupted, either header might survive, so **both** tapes must still work. Choosing a queued slot rather than the published one, or retiring the old tape immediately on rename, must each produce a counterexample.

This model assumes a single writer, atomic replacement and correct operation of the stated sync barriers. It doesn't prove Rust filesystem calls, recovery on real hardware, locking, ownership checks or shared recording-piece cleanup. The Rust tests use the actual command, writer, reader and injected IO failures. They exercise both initial slots, immediate and delayed receipts, and two successive interrupted overwrites. Separate tests cover stale lists, collisions, directory contention, deletion and cleanup.

## Input clock

At the start of a normal frame the fixed-point carry is below one 15 ms tick. At most 250 ms of wall time can contribute at up to 5× speed. A 10 ms carry plus 1,250 ms of simulated time can therefore require **84** ticks. The Rust test checks that the final tick still sees the held key before the release stamped at that deadline. There is no new tick cap or change to movement.

`clock.py` checks the credit and successful tick transitions of a linear integer model. Its budget is `ticks * tick_cost + partial < tick_cost + elapsed * maximum_scale`. It assumes nonnegative, bounded segment credit, follows the Rust constants and checks for drift in the corresponding operations. It does not prove the float conversion, event ordering, early-exit path or the complete scheduler. Adding one excess unit of credit and asserting an 83-tick ceiling must each produce a counterexample.
