# SurfLab: saved runs, route memory and learning

**Status: Deep is opt-in. The learned model is offline only.** The audit below describes an earlier baseline (`e90fc6f` plus the first SurfLab changes). Boundary and contract fixes, command archives, multi-prefix resume and the experiments below supersede parts of that baseline. The goals at the end are promotion gates, not a claim that the solver has cleared them. Desktop behaviour: [SURF-FINDER](../../SURF-FINDER.md). Current search: [SOLVE](SOLVE.md). Paths below are relative to WOS-Next; `solve/` abbreviates `tools/surflab/src/atlas/evidence/start/solve/`.

## Phase 4: planning a way through the map

Done differently from the plan below. Deep doesn't build a graph of ramps out of evidence. It fills the space a player fits through from the next gate back to the rider (`src/labroute.rs`), with a toll on climbing, on flying with nothing below and on walking. The search follows that field. The details are in [SOLVE](SOLVE.md#deep-and-quick). No recordings, waypoints or map names are involved.

All three fixtures below that used to get stuck now finish from rest, and a fresh replay confirms them. The course times are in timed ticks:

| Route | Before | Now |
| --- | --- | --- |
| Demise, Main | partial, checkpoint 1 of 3 | finished, 4,643 |
| Sandtrap2, Main | partial, 0 of 3 | finished, 3,593 |
| Sandtrap2, Bonus 4 | partial | finished, 1,256 |
| Garden, Main | finished, 6,417 | finished, 6,462 |
| Colin Blaster 69000, Main | finished, 7,102 | finished, 7,254 |

What it took, besides the field:

* **Terrain as the native mover has it.** The scout for reviewed maps used to fly through rock: on the local mover, terrain was a one-sided floor. An early "finish" on Demise was such a line. Scouts now get every triangle as a slab with all edge planes. Play on local maps has since moved to the same solid terrain.
* **A scout and a follower** on reviewed maps, because the exact native mover is about 50 times slower. If the follower loses the path, the search without a scout still runs.
* **Hopping.** A rider who lands fast jumps on at once instead of running.
* **The relay:** short beams from the most energetic riders of every stretch.

Switching off one part at a time, same step limits:

| Route | All | Without fitted steering (phase 5) | Without relay |
| --- | --- | --- | --- |
| Demise, Main | finished, 4,643 | finished, 4,643 | partial |
| Sandtrap2, Main | finished, 3,593 | finished, 3,629 | not measured |
| Sandtrap2, Bonus 4 | finished, 1,256 | finished, 1,027 | partial |
| Colin Blaster 69000, Main | finished, 7,254 | finished, 7,079 | finished, 7,207 |

The relay earns its place. **The fitted steering windows don't show a benefit** on these four: every route finishes without them, two of them faster. They stay for now because four known routes are too few to remove them on.

### Ten routes nobody tuned for

The maps were drawn before the first run from our installed maps: a fixed pseudo-random order of map families that appear in no fixture, document or earlier experiment, the first six with stages (Stage 2) and the first four without (Main). Each route ran once, from rest, with the Deep from before phase 4 and the current one. All ten use the local mover.

| Route | Before | Now |
| --- | --- | --- |
| Lux, Main | partial, 241 | **finished, 3,592** |
| Aesthetic, Stage 2 | partial, 143 | **finished, 463** |
| Anzchamps, Stage 2 | partial, 127 | **finished, 705** |
| Artois, Stage 2 | finished, 691 | finished, 738 |
| Elysium5, Main | partial, 512, no checkpoint | partial, 1,293, checkpoint 1 of 5 |
| Interference, Main | partial, 227 | partial, 1,957, no checkpoint |
| Joutsenlaulu, Main | partial, 602 | partial, 1,102, no checkpoint |
| Overgrowth, Stage 2 | partial, 513 | partial, 1,355 |
| Kaaba, Stage 2 | partial, 195 | the same |
| Themeless, Stage 2 | partial, 234 | the same |

**1 of 10 finished before, 4 of 10 now**, and no finish was lost. This is not a comparison at equal work: the old search gives up after 2 to 13 seconds, the new one used up to ten minutes where it failed. Its four finishes took 8 to 22 seconds. Ten routes are a small sample, and they count as development maps from now on.

Open: on Kaaba and Themeless the planner finds no way to the goal at all, and the reason isn't known yet. On the other four the search runs out of time or steps somewhere along the plan.

## What worked and what did not (phases 5–7)

**5. Within-map learning.** On a failed timed local leg, Deep can try a wider beam and then an adaptive retry. The adaptive pass draws twelve short steering windows at a branch point, fits delay, duration, angle and side to at most four distinct successful motion cells, then tries twelve more. It only compares equal-length continuations from that snapshot. This distribution is thrown away on leaving the branch. Only replayable commands survive. Reviewed maps use a separate geometric approach and lift recovery, not this fit. The comparison below is of whole planners; it does not isolate the contribution of the fit.

| Main from rest | Quick | Quick resume | Deep, fresh | Separate Watch |
| --- | --- | --- | --- | --- |
| Garden | partial, stage 4 | partial, stage 4 | verified 10 stages, 6,417 timed ticks, 1,885,827 search steps | same finish |
| Colin Blaster 69000 | partial, stage 3 | partial, stage 3 | verified 9 stages, 7,102 timed ticks, 8,378,119 search steps | same finish |

Both are development maps, **not** evidence for transfer. No reference line, playback snapshots or special-case waypoints were supplied. Colin also required support for ordinary on-entry Momentum teleports. These changed local maps are excluded from the older local upload contract.

**6. Evaluation.** In a disposable desktop installation with trusted local maps and zones, choose disjoint map families **before** training. Use explicit family names for variants. This experiment does not open the guide store, replay library, account or network. The absolute output file must not exist. Example syntax (use your own installed map names):

```bash
model="$(mktemp -d)/local.srank"
exe=target/release/wosnext
"$exe" --surf-study train   "$model" family_a/map_one:1 family_a/map_one:3
"$exe" --surf-study test    "$model" family_b/map_two:1 family_b/map_two:2
"$exe" --surf-study revisit "$model" family_b/map_two:1 family_b/map_two:2
```

The evaluator rejects overlapping training families, names and identical BSPs. A caller must still group edits and keep validation out of test. Cold tests start with no memory. Revisit first builds one untrained bank per case, then gives copies of the same bank to each arm. Seed work is reported separately. Each arm gets a fresh world, the same Quick action menu and a 1.5M movement-step cap including any prefix rebuild. Each output must replay from rest. A wall timeout invalidates a comparison. The arm order rotates. The shuffled control uses a deterministic pseudo-random preference with the same lane and influence as the model.

**7. Transfer trial: no promotion.** The offline local-only ranker uses 28 bounded predecision features and pairwise regularized logistic regression. It compares proposals from one state, using a finish, a real split, sustained landing after flight, live continuation or reset as the short-horizon outcome. Ties and identical features give no vote. It gets one lane, never a veto or a terminal decision. Only the fitted model and compatibility/group identifiers are saved, not training commands. `src/labrank.rs` contains the features and fit; `src/play/finder/local/{study,learn}.rs` own the experiment and labels. There is **no** in-game model loading.

The fixed local split used 8 training routes from 4 families (3,202 pairs), 4 validation routes from 2 families and 10 test routes from 5 other families. Results count verified routes, not partials or survival time:

| Set | Baseline | Learned | Shuffled control |
| --- | ---: | ---: | ---: |
| Validation, cold | 0/4 | 0/4 | 0/4 |
| Test, cold | 3/10 | 3/10 | 4/10 |
| Test, identical revisit bank | 3/10 | 3/10 | 3/10 |

No paired finish win or loss versus baseline on either test. On the three common cold finishes the model was slower twice and tied once. Replay-based revisits improved all three baseline times (477→453, 403→402 and 195→162 timed ticks), but did not convert a partial. This small sample does not establish generalization. Do not tune against it and then call it unseen. Longer transfer labels, family-level confidence, an independent split for the model, broader map coverage and render-frame measurements remain open. The model stays out of normal search.

## Decision

Keep the fast simulator. **Save exactly what worked on this map. Learn which moves are worth trying on the next one.** Do those in that order. The course clock and a fresh replay decide whether a line finishes. A heuristic, ghost, database row or model never does.

A surf line is a sequence of *approaches*, not a list of points. Two players can cross the same checkpoint at the same time. One is already below the next ramp, the other has enough upward velocity to reach it. Protect both until their continuations tell us which was useful. The first training example should be a pair like that, not “the longer attempt was better.”

```text
exact restart + inputs → real mover + clock → replay-checked line → private save
                                 ↓
                   contact, exit and split events
                       ↙                   ↘
             map-specific approaches     offline comparison data
                       ↓                      ↓
               starting candidates       optional move ranking
                       ↘                     ↙
                      bounded search → fresh replay
```

F6 should never wait for a training job. Watch a saved line, improve a known route and search from scratch are different actions.

## Audit: what to keep and what blocks reuse

Keep the two movement backends, real tick simulation, isolated worker, bounded display stream, clean-start verification and the distinction between partial and finished. The local solver already chains input blocks. Native search already distinguishes sustained exits and can repair a verified suffix. Use these rather than building a second physics engine.

| Priority | Evidence in this revision | Required action / falsifier |
|---|---|---|
| Blocker, reproduced | `src/play/finder/local/search.rs` `Plan::clock` accepts `Course::finished()` for either handover or END. `src/commands.rs` `Route::finished` distinguishes them. A synthetic Stage 1 that bypasses Stage 2 and reaches END passed the former, failed the latter. | Validate the **selected** boundary in exploration and replay. For a standalone intermediate stage require its next handover; for the final stage require END. Test both good cases, bypass, full track, bonus, reset and terminal tick. Do not change the general course clock's intentional rules. |
| Blocker, reproduced | The new read-only `Attempt::checkpoints` in `src/course/saved.rs` changes a tracked source. The earlier lib/bin tests missed `tests/contract.rs`. | Refresh the `sources` entry per `src/contract.txt`, without changing `rules` for an accessor. Run the integration test explicitly. Include new `solve/aperture.rs` when packaging; a tracked diff alone omits it. |
| High, code path | `solve.rs::branch` interrupts on leg change, not gate credit. `solve/itinerary.rs::advance` then keeps only the furthest cohort and clears earlier reserves. One crossing can consume up to 13 further ticks steering at the old goal and eject a better later approach. | Stop the action on a real split; retain a small competing cohort with its **own** goal and clock. Test a slow first crossing vs a later one that alone clears the gap, including an alternate entrance. Never restore a reserve against another split's target. |
| High, scoring | Local `Node::save` and `explore` count **ticks boarding**, not transfers. The first 96 add 0.84 score units each to partial selection, then 0.24 each. Repeated contact can mask a stall. `actions` only offers some board controls at 16-tick boundaries. | Isolate exploration score from durable progress. A long ride on one wall must lose to an actual useful transfer. Interrupt or branch on contact entry, exit and checkpoint; test a ride entirely inside ticks 3–10. Track elapsed ticks per node, not `round * STRIDE`, before introducing variable lengths. |
| High, evidence | `src/play/finder/local/tests.rs` checks two single samples in broad coordinate bands on partials. `tools/surflab/tests/solve.rs` checks an aim and a third printed ride. Neither proves an ordered usable transfer. | Assert timed gate events, ordered sustained source and destination rides, intervening air with no ground/warp, exit velocity and continuation. Negative controls: graze, repeated wall, reverse order and teleport. Use `tools/surflab/src/atlas/evidence/stream.rs` as the reference, not as a claim that every patch is a distinct ramp. |
| High, persistence | `src/labfeed.rs::Batch` and `src/play/tas/rec.rs` describe poses, not commands. Public playback can also carry `Phase::Verified`. `Finder::update` treats worker completion as a fresh result. | Separate **origin**, **replay status**, **route** and **permission to post**. Never turn a load, cached finish or training job into a live submission, receipt, player best or auto-prompt. Test with `tas_prompt 1` and a signed-in profile stub, no network. |
| Medium, resource limits | 288 native rounds × at most 14 ticks = 60.48 s timed, often less; local 288 × 16 = 69.12 s **including run-up**. Local stall after 32 rounds = 7.68 s simulated. Its timed passes share 55 s wall time, but a fallback can get a fresh budget. `finder/job.rs` times out at 90 s. `labfeed::LAST` is a wire limit, not an ideal planning horizon. | Expose stop reasons and budget accounting. Test a valid finish beyond 96 decisions, then beyond a single window by verified continuation. Keep whole-job limits, preview and archive sizes separate. Budget exhaustion is not negative evidence about physics. |
| Medium, frame time | `src/ui/lines/lab.rs` simplifies strokes but still scans the lead each frame. `finder/job.rs::Drop` can synchronously wait on a killed child. Fewer preview bytes are not an FPS measurement. | Measure UI build, frame p50/p95/p99 and cancel/map-switch stalls with fixed camera and identical builds. Compare idle, solver without overlay, preview and final playback. Move static sample/marker indexing to receipt and child reaping off-frame if measured. No file I/O, replay or training on the render thread. |

### First four development cases

Now finished, all four; see phase 4 above. The table is kept as the state before it.

These are **known development fixtures**, never evidence of generalisation. I reran the earlier desktop binary on the four local cases. Passing its full-precision playback samples back through the course timer reproduced the events below. That diagnostic is not a substitute for the solver’s own command replay. No map assets or recordings should be committed.

| Case | What happened | Next experiment and success condition |
|---|---|---|
| Garden, Stage 7 | Verified 593 timed ticks (8.895 s). Ring alignment is a useful hint, not proof of an opening. | Save a golden command line privately. Cold load must replay the exact departure, legal handover and time. Rotated and offset synthetic openings, solid reset disks and non-default gravity must not create false finishes. |
| Demise, Main | Correct opening ramp chain; checkpoint 1 of 3 credited at tick 889. Partial at 948. The problem has moved to the exit from that split. | Log credited gates and velocity through the first split. Keep alternate exits until the next landing; compare later gate success at the same work budget, not number of rides. |
| Sandtrap2, Main | Two main ramp regions; partial at 797 ticks with 0 of 3 required checkpoints. Extra ticks did not buy a split yet. | Retain an initially backwards drop and return under the start. First goal: prove checkpoint 1 by timer, then compare both checkpoint 2 entrances, not distance to their average. |
| Sandtrap2, Bonus 4 | Four boarding intervals (116, 22, 91 and 27 ticks); partial at 572 ticks. At the end of this trace the player is below the finish and still descending. | Rewind to **before** the last launch, then one transfer earlier. Vary entry height, exit tick and yaw profile. Report signed height/side miss and approach speed at a crossing plane when reached. Require the actual bonus clock at END. |

## Storage and trust boundaries

Keep three independently resettable stores in a user-writable, profile-local SurfLab directory. Resolve it before worker launch: the native child starts in the map directory and the local worker initialises paths differently. No files beside BSPs, player recordings, game installs, submission queues or in the repository. Default to local only; expose size, delete per map, reset model and disable learning. No scraping, downloading demonstrations or training on player runs by default.

| Store | Identity and contents | When it may help |
|---|---|---|
| **Solutions** | Exact map key + route. Best replay-verified command sequence from the selected restart, including run-up, departure index, timed ticks, stop event, command count, integrity check and version. A preview is optional and disposable. | Same compatible course and route. Play or improve, never silently replace a better line. |
| **Frontier** (useful unfinished approaches) | Same key plus search/event schema. Bounded diverse input prefixes with replayed splits, contact and launch summaries, exploration seeds and exhausted action ranges. Record failures with context and budget. | Resume work on this course, backtrack before a poor setup. A partial is never a best time. |
| **Experience and model** | Versioned feature/action definitions, movement domain, paired outcomes, source group and split, training configuration, seed, counts, metrics and previous accepted model. | Rank candidate actions on unfamiliar geometry. Does not supply a route, directions in world coordinates or verified status. |

**Exact map key:** backend and effective mover/replay revision, tick interval, relevant movement settings and hull, BSP digest, zone digest or explicit absence, resolved restart semantics, origin and requested target (`Main`, `Stage(n)`, `Bonus(n)` are distinct). Use existing pinned and local file identities and `COURSE_ID`; also cover local movement/trigger changes not tracked by that ID. Re-check mounted bytes on use. A map name is a display label only. Changing search weights alone does not invalidate a command solution. A changed map, zone, physics or origin is a cache miss. An incompatible feature schema disables the model, not playback.

**Capture point:** keep `Node.path` in the native worker before `solve.rs::report` moves it into the checker tape. On local maps use `Line.block.line()` beside `Line::replay`, not a copy of the ghost in the UI. Only publish after the final replay succeeds. This also lets the existing solver act as the baseline while storage is added.

**Format:** start with bounded, versioned per-route files and a rebuildable index; no database service required. Reuse validated `commands::Input` encoding and the applicable checker, not raw structs. Native `.wosc` supports reviewed Main/stages; `WOSLOC01` has a different route/build contract. Do not disguise partials, practice lines or native bonuses as either. Use a private tagged envelope, reject unexpected restarts and non-finite fields, bound lengths before allocating. No serialized `Snapshot`, C pointer, `Moment`, RNG object or client saves. Never reconstruct a stick input from a `.rec` sample.

**Save transaction:** a search worker returns one bounded private command bundle over a separate extension after the last replay frame. Keep ordinary preview packets separate. `Job` validates terminal packet, EOF and successful exit. An off-frame store task checks request identity, cancellation generation, provenance and bounds, rechecks the incumbent under a per-key writer lock, then atomically commits a durable file on the same filesystem. Reap abandoned staging files. Bad data, disk full, cancellation, stale jobs and concurrent completions must leave the last good result intact. A cache failure must not fail a valid live run. Batch training uses the same protocol per completed work unit; pausing preserves the last committed unit.

**Load and resume:** open a fresh isolated worker, validate identity, replay from the authored restart with the real clock and triggers, and compare departure, expected event sequence, terminal state and exact time. A divergent entry is quarantined; continue cold. Rebuild in-memory snapshots only from valid prefixes. A resumed search starts from several such states plus a cold lane; it is not a byte-exact suspended process. No splicing trajectories from different arrivals. Verify every improved solution again from rest. Saved playback uses a non-fresh display path; a model score never changes `can_submit`.

## Implementation order and gates

1. **Correctness and measurement.** Address blockers above. Add a versioned headless report per attempt: backend, exact route key, seed, config, steps by phase, elapsed wall time, replay time, budget/stop reason, credited checkpoints, transfers, continuity breaks and tick count. Keep it out of preview stdout. Run synthetic and private case tests before changing policy. Gate: no accepted wrong boundary, deterministic fixed-step baseline and matched render measurements.
2. **Save/load a solution, no learning.** Start with Garden 7. Support explicit Save, Watch, Forget and cold replay. Add native Main, native bonus and timed local adapters one at a time. Untimed/free-play remains practice only. Gate: round trip after process restart, reject corrupt/truncated/wrong-key files, concurrent best wins, no prompt or public/player-record side effects. A current best survives a failed improvement.
3. **Save approaches and solve longer routes.** Keep a small set (start with 8–16 per split under a byte cap) across distinct arrival headings, height, speed, vertical velocity and contact sides. Prefer true gate credit; within a gate preserve non-dominated speed/height/time alternatives, not just a screen-space closest line. Bound duplicate cells and loop visits. Store periodic before-launch prefixes and retry **upstream** when a late exit is infeasible. Advance the planning window by replayed progress while keeping a whole-route tick/step budget. Gate: resume an unfinished run after restart, prove an earlier decision can be revised, then complete a deterministic multi-window synthetic course. Never truncate the verified tape to fit the overlay.
4. **Build a route graph from evidence.** Nodes are ramp approach regions, apertures, teleports and timer gates with multiple entry states; edges are candidate transfers with a range of viable exit states. Distinguish geometric hypotheses, simulated observations and fresh replay. Use reachability, hull clearance and authored transitions for proposals; allow returns, detours, multiple goal polygons and route branches. Record a failed attempt as evidence for its entry state, never a permanent blacklist. Bias planning toward a chain that can reach the *following* obstacle. No map-name scripts or perfect-centre assumption.
5. **Optimise hard transfers in Deep mode.** Borrow Jargon's idea of improving short steering windows without requiring a guide. Start with a verified prefix. Sample exit delay, turn direction, duration and strength; compare continuations from the same state under equal steps. Fit the next sample distribution to diverse successful candidates (cross-entropy method) and keep uninformed exploration. If no candidates work, back up a transfer rather than narrow forever. Tune time only after a finish. Gate: A/B against the existing search plus memory at equal work; no loss of verified incumbents.
6. **Train a small cross-map ranker offline.** Start with a transparent linear or small tree model, not end-to-end reinforcement learning. Log alternative actions and their continuations from the same prefix, including sampled rejected branches. Label actual next-gate credit, sustained landing with useful exit and downstream survival; separate resets, stalls, horizon truncation and timeouts. Include local features in ramp/travel axes: tangential and normal velocity, signed height and lateral gap, slope, curvature, target clearance in hull widths, time to contact, speed cap and gravity. Exclude map names, absolute coordinates, patch IDs and future outcomes from inputs. Keep local/native domains separate until transfer is measured. Only optional, permitted command tapes give imitation labels. Pose-only ghosts can suggest geometry, never exact input labels.
7. **Only deploy a model with evidence.** Freeze train/validation/test by entire map family and variants before collecting. Keep all stages and bonuses of one map together. Disable route memory, demonstrations and updates on unseen tests. Compare cold baseline, memory-only on revisits, learned-only on unseen maps, and combined on revisits with matched seeds and simulation steps. Include feature computation and warm-up in wall time. Report per-map paired wins/losses and uncertainty, not just an aggregate. Primary: fraction of replay-verified finishes. Secondary: true splits reached, transfer success, steps/time to first finish, best verified ticks, CPU/RSS and render p95/p99. Ship only if unseen results improve reliably without weakening verification or Quick responsiveness. Otherwise keep the simpler solver and map memory. Test set used for tuning becomes development data; replace it.

## One training experiment, end to end

At a replayable pre-exit prefix, try a fixed small menu of earlier/later carves plus coast. Give each the same continuation budget. Reuse the mover’s actual contact and clock events. Record `(geometry and velocity before decision, candidate, outcome, steps, stop reason)` plus private grouping metadata. Prefer a move that reaches the next legal split over a dead end; otherwise prefer a useful distinct landing with a feasible continuation. Do not train on ties or infer that an untried action failed. A timeout is inconclusive. Keep a sample of actions outside the current policy’s favourites to avoid reinforcing its blind spots.

The first model only reorders a subset of proposals. Keep fixed exploration and the original lanes; a missing or incompatible model changes nothing. Compare against equally expensive unlearned steering changes and randomised ranking. If improvement disappears without the map cache, report a map-memory win, not learned transfer. Before any real-map training, test on generated pairs of ramps with varied slope, side, gap, height, gravity, apertures and decoy surfaces. Hold out whole geometry families as well as real maps.

## Where the code should live

- Shared library: small `lab` modules for typed route/run identity, outcome/stop reason, event summaries, bounded command envelope and pure ranking features. Keep `src/labfeed.rs` a display protocol. Share data contracts, **not** physics or timer implementations.
- Native worker: keep `solve/{pilot,rank,landing,itinerary,adaptive,refine}`; emit events and candidates at replay. Reuse the existing flight observer. Local worker: split `src/play/finder/local/search.rs` into route/clock, actions, ranking, replay and search driver **one seam at a time**, with unchanged fixed-budget baseline tests before changing policy. No large rewrite of both solvers.
- Desktop: `src/play/finder/job.rs` handles process lifetime, a separate store task owns cache commits, `Finder` owns playback origin and actions. Quick stays the default; always offer cold search. Deep is cancellable and opt-in. Train is a separate CPU-limited headless job with no renderer, login or uploader; yield or pause while playing. A dashboard comes after trustworthy reports.

**First deliverable:** a Garden 7 line saved, loaded in a new process and replayed at the same 593 ticks without changing player records. **Second:** resume Bonus 4 from several different approaches and show whether another exit actually clears the lip. Only then is there enough trustworthy experience to begin testing transfer to other maps.
