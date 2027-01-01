# Surf Finder

On a supported timed map, **tap Tab** or type `surfline menu` in the console.
Choose **Main**, a **Stage** or a **Bonus** on the left. Click **Find line**
or press **F**. Try `surfline 5` on Garden for a short example with several
ramp transfers. You don't need a demo or an online account.

* **Main** starts at the beginning and tries to continue across actual stage
  transitions. The search is bounded, so on a long course you may see only
  the first few stages. It never splices separate stage runs together.
* **Stage** searches the selected stage from rest. **Bonus** starts on the
  chosen bonus track and follows its own timer and checkpoints.
* Amber before **START** is the approach. **JUMP** is a takeoff and white dots
  are ramp entries. Cyan trails are candidates; red crosses show some of the
  alternatives the search discarded. The overlay is visible through walls.
* A **green** line reached a finish and replayed from rest. Main and stage
  finishes are checked with the recording checker. A **Local** bonus finish
  is replayed against the bonus timer, not certified as a recording. An
  **amber partial** line only got partway. No result is posted automatically.

## Watch or ride

Tap Tab again. Click a camera button or press **C** in the pinned menu to
cycle views. The result loops, with a rider animated from its movement.

| Camera | What you see |
|---|---|
| Chase | Follow the guide from behind (default). |
| First person | See the guide's actual look direction and eye height, including crouch. The guide model is hidden. |
| Start | A stationary camera looking along the approach. |
| Free | Hold right mouse to look around, move with WASD, rise with jump and descend with crouch. |
| Play | Return to your own rider with the line still visible. |

Watching doesn't pause your real timer. In the four spectator views your
movement keys don't steer your player. **Practise** (P) explicitly leaves
your current attempt for a new unranked drill. **Hide** (H) removes the line;
**Cancel** stops a search. **Pause** (Space), **0.5x** (M) and **Replay** (R)
affect the guide only. These shortcuts apply in the pinned menu, not in play.
Selecting a different route and starting a search replaces the old guide.
Changing maps discards the guide and stops its worker.

## Submit a local TAS

After a verified main or stage finish, click **Submit TAS** in the viewer
or on Tab, or use `surfline submit`. This saves the line you just watched
under its own route. **Tab → TAS** (T) shows the fastest ten distinct lines
on each route. Click a row or press Enter to replay it. Run-up before the
start marker doesn't count. Partial lines and bonus previews can't be submitted.

The viewer shares the demo controls: drag the timeline to scrub, Space to
pause, Up/Down for speed, F for cameras, R to replay and Esc to close. A TAS
has no playable snapshot, so **Replay** and **Submit TAS** replace the save
and takeover buttons. Use **Tab → Play** to return to your rider.

TAS times are local to this computer, separate from Clean and Segmented.
Nothing is uploaded. The game stores visual samples in `tas/<map>.tas`, not
commands or a recording for the checker. `--factory` keeps them in memory
until you leave the map.

## Console examples

```text
surfline menu
surfline main
surfline 5
surfline bonus 2
surfline camera first
surfline camera chase
surfline camera start
surfline camera free
surfline camera player
surfline pause
surfline back
surfline step
surfline slow
surfline replay
surfline submit
surfline off
```

`surfline` by itself tries the current stage or bonus. `back` and `step` pause
and move one tick. Leave `cl_drawhud` on for labels and lines. The search uses
a separate local process; the viewer receives drawing samples, not commands to
apply to your character. A launch permits at most one accepted jump through
departure, with no landing back on the pad before the timer starts. This doesn't
change human movement rules. No search guarantees a finish or an optimal time.

Use the original lowercase `<map>.bsp` beside `zones/local/<map>.json` under
`maps/`. If you still have an older desktop executable, run `./wosnext --build`.
See [search details](tools/surflab/SOLVE.md) and [recording comparison](tools/surflab/FINDER.md).
