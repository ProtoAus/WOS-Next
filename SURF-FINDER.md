# SurfLab

On a playable map, press **F6** or type `surflab` in the console.
`surfline menu` opens the same window. **Tab** is just the leaderboard.
You can change the SurfLab shortcut in Key bindings.

Choose **Main**, a **Stage** or a **Bonus** with the mouse or Up/Down.
Choose a camera, then click **Find line** or press **Enter**. Try `surfline 5`
on Garden for a short example with several ramp transfers. You don't need a
demo or an online account. Reopen SurfLab to check progress or cancel.

On local maps, SurfLab uses the same collision, triggers, moving platforms and
timer as your rider. It aims for the next required checkpoint or stage, tries
different approaches and keeps some fast, high or ramp-riding alternatives.
Without a timer, **Free play** explores from spawn and can only show a partial
line. If overlapping starts arm the wrong timer on every launch, you get a
partial practice line from the selected pad, never a finish on the wrong route.
Viewer-only map previews have no mover and can't run a search.

On supported public courses, SurfLab shows up to three of the fastest WOS TAS
times for the selected route. **F5** refreshes them. Open **Tab → WOS TAS**
for the full standings and replays. These times are separate from the line
being tested; browsing them never posts a run.

* **Main** starts at the beginning and tries to continue across actual stage
  transitions. The search is bounded, so on a long course you may see only
  the first few stages. It never splices separate stage runs together.
* **Stage** searches the selected stage from rest. **Bonus** starts on the
  chosen bonus track and follows its own timer and checkpoints.
* Amber before **START** is the approach. **JUMP** is a takeoff and white dots
  are ramp entries. Cyan trails are candidates; red crosses show some of the
  alternatives the search discarded. The overlay is visible through walls.
* A **green** line reached a finish and replayed from rest. **Local finish**
  means the local mover and clock reproduced the line, not a certified record.
  On reviewed courses, Main and stage finishes use the recording checker. A bonus finish
  is replayed against the bonus timer, not certified as a recording. An
  **amber partial** line only got partway. No result is posted automatically.

## Watch or ride

In SurfLab, click a camera or press **C** to cycle views. During playback,
**F** switches spectator cameras without opening a menu. The result loops,
with a rider animated from its movement.

| Camera | What you see |
|---|---|
| Chase | Follow the guide from behind (default). |
| First person | See the guide's actual look direction and eye height, including crouch. The guide model is hidden. |
| Start | A stationary camera looking along the approach. |
| Free | Hold right mouse to look around, move with WASD, rise with jump and descend with crouch. |
| Play | Return to your own rider with the line still visible. |

Watching doesn't pause your real timer. In the four spectator views your
movement keys don't steer your player. **Practise** (P) explicitly leaves
your current attempt for a new unranked drill. In SurfLab, **H** hides the
line or cancels a search. **Esc** closes the panel without stopping the guide.
Selecting a different route and starting a search replaces the old guide.
Changing maps discards the guide and stops its worker.

## Post a public TAS

Local guides cannot be submitted. After a supported **Main**, **Stage** or
**Bonus** finish, choose **Post to WOS** in the viewer
or SurfLab, or enter
`surfline submit`. Sign in through Steam in the WOS window. If needed, first
[link your account](https://proto.bar/ftesurf/board/link). The game attaches
the sampled `.rec` for that run to the [WOS TAS form](https://play.proto.bar/tasup/).
Check the account, then click **Upload and check** to submit. Your Steam name
and a downloadable replay will be public if WOS publishes it. Close the window
before confirming to cancel. WOS can also hold the submission for review or
refuse it. No partial line or downloaded replay can be submitted.

Choose a stage in F6 **before** searching. A stage runs to the next start
or, for the last stage, the map finish. Stage 1 and Main rank separately.
The game creates the `.rec` automatically; there's no file to find or convert.
It never posts automatically. For an automatic prompt, set `tas_prompt 1`
in the console. It opens the form on a new best for that route since loading
the map. You still confirm on WOS; `tas_prompt 0` (default) turns it off.
If WOS doesn't support stage uploads yet, the game won't send the recording
or put your time on Main instead.

**Tab → WOS TAS** (T) reads WOS's public standings for the selected Main, Stage or Bonus.
Press F5 to refresh. Click a row or press Enter to watch its recording. Drag
the timeline to scrub, Space to pause, Up/Down for speed, F for cameras, R to
replay and Esc to close. TAS runs never enter Clean or Segmented times.
Move the mouse to show the controls again. Use **SurfLab → Play** to return
to your rider.

These actions use Python 3; the upload window also needs PyGObject and
WebKitGTK 6 (`python-gobject` and `webkitgtk-6.0` on Arch). No cookies are
saved by the game. `--offline` and `--factory` disable both reads and uploads.
Old local `.tas` files are left alone and never imported or uploaded.

## Console examples

```text
surflab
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
apply to your character. On reviewed courses, a launch permits at most one accepted jump through
departure, with no landing back on the pad before the timer starts. This doesn't
change human movement rules. No search guarantees a finish or an optimal time.

Local searches check the mounted BSP and zone contents again. Reload the map
if you've changed either file. For reviewed courses, use the original lowercase
`<map>.bsp` beside `zones/local/<map>.json` under
`maps/`. If you still have an older desktop executable, run `./wosnext --build`.
See [search details](tools/surflab/SOLVE.md) and [recording comparison](tools/surflab/FINDER.md).
