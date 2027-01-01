# CPU loading and optional Goose experiment

WOS-Next uses standard-library scoped Rust workers during map loads. They share immutable inputs and write to disjoint outputs. `--load-threads 1` is serial. `0` (default) limits the caller plus helpers to four logical CPUs, leaving at least one available if possible. A manual count of 1–8 is capped at available parallelism. This is a limit, not a promise of exact OS thread counts.

* Source BSP directory entries are range- and expansion-checked before decoding. On sufficiently large inputs the loader starts the largest compressed sections first, then consumes the results in the original directory order. At most four decoder jobs run together; each has its own liblzma state with a memory estimate capped at 68 MiB. Decoded map bytes have a separate budget. Cached Anubis loading bypasses this step.
* On Source maps up to 64 MiB with a compressed light stream at least 4 MiB and at least three workers, one decoder runs alongside geometry normalization and asset resolution. Its full decoded output is charged to the asset budget, and one worker slot stays reserved for it. Only the finished map is returned. While active, `load_bsp_ms` measures the other sections and `load_overlap_ms` measures the combined wall time including resolution; don't add them together. The original BSP may stay resident through this overlap. Smaller jobs keep the normal schedule.
* Optional `--light-cache-mib N` keeps up to eight decoded light sections in memory for later loads in the same process. The default `0` disables it. The cap (0–256 MiB) includes both compressed keys and decoded bytes, not the current map or small bookkeeping structures. Oversize, missing or changed entries use normal decoding. Cache hits require byte-for-byte equality of decoder properties and payload, plus an identical decoded length. Only successful expansions can enter this cache. BSP checks, asset lookup and the lighting bake still run. First visits may be slower because the cache copies both buffers. This is independent of the Vulkan texture cache and never writes a cache file.
* The lightmap layout is fixed before workers fill bands of the two texture planes, including the one-texel borders. Faces spanning bands stay disjoint. Workers share immutable RGBExp conversion tables, initialized once per exponent (about 577 KiB in total on x86-64, no map data). Each active band has about 32 KiB of scratch space for reduced sample positions and two private 512-entry tables. Directional reuse requires an exact match of all four samples or of one channel and all four exponents. A slot collision only causes a fresh conversion. Those caches never cross a band, map or HDR/LDR boundary. Visibility rows are independently decoded into a contiguous bitset. Small jobs run serially. There are no worker threads left spinning between frames.
* Embedded textures referenced by local material scripts are decompressed into separate slots, largest first (up to four workers and a 384 MiB speculative output ceiling inside the existing budget). The resolver still consumes assets in the original order, including Steam fallbacks. Distinct prop models decode once, then workers expand and light instances directly into their assigned vertex ranges. Group bounds are computed in parallel after sorting.
* An interactive map change draws the loading screen once. A scoped thread prepares the next CPU scene while the SDL thread services events. The simulation is stopped, not running a second world. Close requests take effect after the CPU job joins. Only the main thread touches SDL, GPU objects and the native mover. The native mover independently checks the same BSP buffer, then stages collision and triggers separately from the live player. CPU, collision or GPU staging errors keep the previous scene and practice history. Activation discards the previous world only after the new upload succeeds. If optional history storage fails, gameplay continues without saves or rewind.
* The Vulkan window, device, pipelines and font survive interactive switches and gallery runs. Texture residency is keyed on the descriptor, each mip length and its SHA-256 digest, not the path. `--texture-cache-mib 0` disables it. The default 128 MiB (maximum 512 MiB, 4096 entries) limits cached **payload** bytes, not VRAM overall: old and pending scenes, driver overhead, staging buffers and level-specific lightmaps are separate. Workers hash the largest eligible textures first, without changing binding order. A repeated texture needs only one upload even on a cold load. Lightmaps, oversized payloads and the font stay out of this cache. Aborting before submission preserves both the old entries and their eviction order. Steam discovery is not a live installation watcher.
* In `--load-profile`, `hits` / `saved_bytes` count reused bindings from earlier loads; `shared` / `shared_bytes` count additional bindings of a **new** image in this upload. These categories do not overlap. `upload_bytes` counts the actual scene texture payload submitted, excluding the font. On the same inputs, the sum of all three byte counts should match `upload_bytes` with the cache disabled. Neither payload savings nor timings of individual phases establish a frame rate improvement.

## Reproduction on a configured local build

Commands below assume locally installed maps, game content and a release binary. Use the owner's guard before and inside queued runs. The diagnostic mode prints JSON with lightmap, direction and visibility hashes and scene counts; it needs no window. It doesn't export any map bytes. The phase timings go to stderr and stop **before** hashing. `--load-profile` also works during actual play, where it adds separate movement and video timings.

```sh
./queue.sh nice -n 19 unshare -cn target/release/wosnext --factory --map surf_anubis --load-check --load-profile --load-threads 4
./queue.sh nice -n 19 unshare -cn python3 -B tests/loader/measure.py surf_anubis
./queue.sh nice -n 19 unshare -cn python3 -B tests/loader/measure.py surf_boreas --threads 1 0
```

`measure.py` compares output across modes and reverses the order on alternate rounds. It discards one warm-up per mode. Use `--baseline PATH_TO_PREVIOUS_BINARY` for an end-to-end `--inventory` comparison against an earlier build; that timing includes process creation, validation, reporting and teardown but **not** a window or GPU startup. Never compare process times from `--inventory` and `--load-check` to each other. These are warm filesystem tests, not cold storage benchmarks.

### Repeated map changes

On a configured, idle Linux test machine, run `WOS_VALIDATE=1 WOS_REUSE_CHECK=1 WOS_SWITCH_PAIRS=10 bash tests/switch.sh` under the usual guard and game lock. Each pair goes from Anubis to Boreas and back. The private display test checks one Vulkan device, rejects unknown maps, reads back both final scenes and quits normally. It also checks for one texture submission per accepted map, stable total payload across revisits, consistent reuse counters and the default cache limits. `WOS_SWITCH_PAIRS` accepts 1–50 (default 1). Keep runs short on shared machines.

For multiple pairs, `memory.jsonl` in the printed evidence directory records process RSS and high-water mark in KiB at each switch. Resident VRAM is recorded only if the kernel exposes it per DRM client. Compare the same map after warmup; neither a single peak nor an absent VRAM counter proves a leak or its absence.

## In-engine Goose vs Rust

Rust is the default. The optional `goose` Cargo feature compiles [two native kernels](../../loader/kernels.goose) into the game. No runtime compiler, scripting, subprocess or network is needed. Use the [aardappel/goose](https://github.com/aardappel/goose) compiler at `939062a6f43ec074a969bffe6ad2324689dbe5da`, Clang and a little-endian 64-bit host. Point `WOS_GOOSE` at a trusted local compiler by **absolute path**. The generated C and header live only in Cargo's output directory. Keep the experimental executable separate from your normal one:

```sh
export WOS_GOOSE=/absolute/path/to/goose
./queue.sh nice -n 19 unshare -cn cargo build --locked --offline --release -j1 --features goose --target-dir target/goose
GOOSE_THREADS=4 ./queue.sh nice -n 19 unshare -cn cargo test --locked --offline -j1 --features goose --target-dir target/goose -- --include-ignored --test-threads=1
GOOSE_THREADS=4 ./queue.sh nice -n 19 unshare -cn target/goose/release/wosnext --factory --map surf_anubis --load-check --load-profile --load-threads 4
./queue.sh nice -n 19 unshare -cn python3 -B tests/loader/measure.py surf_boreas --threads 4 --goose target/goose/release/wosnext --rounds 5
```

Set `GOOSE_THREADS` to the **effective** `--load-threads` limit. Otherwise the feature build uses Rust rather than starting a larger pool. Check for `load_goose enabled=true` in the profile. The comparison script sets the variable on the Goose process only, checks that both dispatches were enabled and compares the scene diagnostics. These hashes do not cover every vertex or draw; the bounds tests compare directly against the scalar implementation.

The first kernel expands visibility rows with `par for`; the second computes indexed bounds with `par for` across groups. Material sorting clusters expensive meshes together. The caller stripes the groups across chunks and restores group order afterward. Inside a mesh the six running extrema replace the per-group `simd for` block reductions; the compiler can still pack the independent axes. Rust retains the special bounds for sprites, sky and weather. Each call starts and stops the Goose runtime on the invoking thread. That overhead is part of the measurement, since the load thread may change and no spinning pool should be left in gameplay. Compare `load_bounds_ms` and `pvs_ms` separately from `load_to_scene_ms`. A faster bounds pass alone need not make a whole map load faster. Rust remains the default.

## Isolated Goose vs Rust kernel

The optional [Goose compiler](https://github.com/aardappel/goose) is not a dependency of the game, launcher or normal test suite. The reference here is `939062a6f43ec074a969bffe6ad2324689dbe5da`, using the native Clang backend, not the interpreter. Given a local build of that compiler:

```sh
mkdir -p target/loader
rustc --edition 2024 -Copt-level=3 -Coverflow-checks=on tests/loader/pvs.rs -o target/loader/rust-pvs
goose build --cc clang tests/loader/pvs.goose -o target/loader/goose-pvs
./queue.sh nice -n 19 unshare -cn python3 -B tests/loader/compare.py surf_anubis target/loader/rust-pvs target/loader/goose-pvs
```

`compare.py` works on a local, hash-pinned, nonempty Source visibility lump. Extraction and Python reference decoding happen outside the measured region. The two programs time allocating and filling the same row-major visibility output. The harness checks the complete final bytes from each variant against a separate Python decoder, then removes the temporary directory. Only run binaries you trust. Both standalones use fixed filenames inside the harness's temporary directory; don't run them from a game content directory.

The first timing includes thread setup. Later timings show repeated work; Goose reuses its `par for` pool, while Rust uses the production load-scoped workers. Both report this distinction. It is a comparison of these implementations, not a universal language ranking. Visibility is only one piece of loading; the game never spawns a helper executable for it.
