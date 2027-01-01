# Optional Rattle checks

The game and Cargo tests don't require Rattle. This is a developer check for a few small decisions where both accepting a bad change **and** rejecting a good one matter. Run the ordinary Rust regressions first:

```sh
cargo test --offline --locked --features menu-web --bin wosnext 'browser::story::tests'
```

## Story Mode and Events

`story.py` reads the actual `fresh` and `updated_total` signatures and expressions from `src/console/browser/story/` on every run. It makes them public to the checker and adds totality and contract clauses. If you change a function's shape, review its extraction and controls. The checker tests the two expressions under Rattle's semantics, **not** arbitrary Rust, compiled game code, HTTP ordering or the whole update path.

* `fresh` assumes a positive ladder timestamp, as required by the wire decoder. Each tab protects its own accepted time. An account change that would clear a resolved rider on the other tab must also be at least as recent as that tab. Equal times work. An unlinked tab must not hold back the first confirmed identity. `at` is a score calculation time, not a version number for an account link.
* `updated_total` assumes a local book of at most six missions, at most three trophies each, with an existing medal already included in the total and a new medal no worse than it. It proves the total changes by exactly the difference, never decreases, and stays constant on an equal medal. Rust tests exercise those assumptions with real catalogue cuts, duplicate finishes and bonus routes.
* We also require explicit counterexamples for four intentional regressions: the old cross-tab overwrite, blocking first link, rejecting ties and double-counting medals. The preview prover can prove the `usize` rule but doesn't certify a `usize` counterexample with an abstract pointer width. A **separate** paired `u32` version checks that negative control; it doesn't replace the production-width proof. A timeout, parser failure, unsupported proof or missing witness is not a passing negative control.

## Weekly events

`events.py` checks the exact Rust `in_window` expression. It accepts the first instant of an event, rejects its end and rejects every instant outside it. It also requires a counterexample for each off-by-one error. Live mission results, run history and recording cleanup use the same decision. The proof does not cover filesystem changes or determine when a week begins. The Rust regression `weekly_winners_survive_cleanup_even_outside_the_all_time_top_ten` exercises real cleanup selection across Monday 00:00 UTC for mains and bonuses.

## Practice saves and input timing

See [Practice saves and the input clock](SAVES.md) for the `saves` and `clock` suites, including the native retry and hitch regressions.

## SurfLab

The `surflab` suite checks two integer decisions extracted from [the optional offline tool](../../tools/surflab/README.md). Given an uninterrupted stage clock and a positive time to beat, `viable` admits exactly the inputs strictly after departure and before a tie. `paired` requires two complete, non-overlapping 24-tick observation windows within a combined 204-tick budget. Six mutations test both overly loose and overly strict boundaries. These proofs concern the extracted expressions under Rattle semantics, not floating-point motion, contact identity or optimal routes. Run the corresponding Rust tests with `cargo test --locked --manifest-path tools/surflab/Cargo.toml`.

The separate `finder` suite reads the Rust `gap` and `gain` expressions used by [surf-find](../../tools/surflab/FINDER.md). For a positive stage time that fits in its main interval, `gap` accounts for every remaining tick exactly once. For two increasing pairs of split ticks, `gain` is zero on a tie or loss and exactly the difference on a win. Four negative controls omit one term each. This proves the local arithmetic under Rattle semantics, not the replay, interval selection or reachability of a faster route.

`landing` checks separation and integer row bounds in the [landing forecast](../../tools/surflab/README.md#landing-forecast-checks), including high-end clamping, not floating-point physics or the completeness of any line search.

## Rewind and timing

The `rewind` suite checks the native rewind confirmation rule and models the stricter of the saved and replayed timer classifications for each clock. It requires counterexamples for skipping a prompt when the previous try opens first, ignoring a clean stage, and trusting only the replayed classification. It does not prove the viewer, IO or replay engine. Rust regressions in `src/play/record/tests/recovery.rs` and `src/play/watch/again/tests.rs` exercise the actual checkpoint, save and viewer paths. Tests marked `#[ignore]` require the indicated local fixtures and exclusive mover access.

## Camera visibility

`visibility` extracts the main view's `row_key` from `src/scene/selection.rs`. Each valid camera cluster keeps its own visibility row. Negative and out-of-directory clusters share the draw-all key, including when the directory is empty. Counterexamples must catch dropping row zero, aliasing solid space with row zero and accepting the first out-of-range row. This checks the integer key, not map decoding or rendering. The Rust `scene::` tests separately compare group order to a full scan and exercise turns, layer toggles and locked visibility.

## Multiplayer map boundaries

`rooms` extracts `share_map`, the native eligibility decision used by WSR6 pose fanout and map-only chat. Both players must have entered a map and agree on its name **and** build. Their local load counters may differ. Counterexamples must catch including lobby spectators, dropping the build comparison and demanding equal counters. This is not a proof of the transport, privacy of global chat, or the map digest. Run `bash rooms/tools/test.sh` to exercise real protocol exchanges, and `bash rooms/tools/quality.sh` for an impaired loopback link.

## Texture cache

`textures` extracts the Rust `fits` expression from `src/video/cache.rs`. Given a positive charge no larger than the limit and a cache within its limits, it checks that admission preserves both the byte budget and the 4,096-entry cap, and never rejects an entry with space under both. The proof uses `usize`; a separate `u32` run certifies counterexamples for one extra slot, a missing byte charge and wasting an exact fit. Source-order checks are drift guards only. This does not prove texture identity, GPU submission or eviction order. Rust tests exercise uploads, aborts, ownership and the sequential cache policy separately.

## Running the checker

Use Linux x86-64, Python 3.12+, `nice`, `bwrap` (Bubblewrap with user namespaces), a writable temporary directory and these exact local inputs. The script does not download or install anything. Do not run an unknown compiler or bypass the pins. The inputs and upstream licenses are separate from the game.

* Rattle preview [source revision 3237c149](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56), [source tar.gz](https://codeload.github.com/anthropics/rattle/tar.gz/3237c1496bb7566637d2bacf51c67d8c984d4e56) (leave compressed).
* [Third-party x86-64 Linux preview archive](https://github.com/aarondcarr/rattle-automata/releases/download/build-3237c1496/rattle-3237c1496-x86_64-linux.tar.gz), SHA-256 `b789cff3596df023e9e2111917d9581af5771f19610c300db3619bec0fd88441`. Check the archive before extracting `rattle` and `notices` into a disposable tools directory. Use only if you trust this build; a matching digest alone doesn't establish that. `verify.py` pins the **executable**, compressed source and generated library manifest independently.

From the repository root:

```sh
python3 -B verification/rattle/verify.py --rattle /path/to/rattle --source /path/to/source.tar.gz all
```

Use `all` for `story`, `events`, `saves`, `clock`, `surflab`, `rewind`, `visibility`, `rooms`, `textures`, `finder` and `landing` together. Use a single suite name for a focused run (default `story`). Suites have separate case names and must each include both proofs and deliberate regressions. `PASS` means theorem and typing succeeded. `REJECT` means a bad variant produced a counterexample for its specified clause. Both are expected. A failed check returns a nonzero exit status.

The runner checks the pinned logic once per invocation, asks Rattle for each expression's obligations, generates AnTT `grind_qf` proof terms and requires both theorem and typing success. The CLI runs without networking, in a disposable sandbox with the pinned sources and generated proofs read-only, not the repository or the player's files. This is a preview toolchain, not an independent audit of the checker or its trusted logic.

Keep verification small. Add a Rust replay of every actionable counterexample, especially boundary inputs and positive controls. The runner accepts a suite module with `cases()` yielding `(unique_name, function_name, source, expected_failed_clause)` where the last field is `None` for a proof or a one-based postcondition number for a negative control.
