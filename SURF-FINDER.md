# Surf Finder

**Tap Tab**, select a main-course stage and click **Find line** (or press **F**).
The Main row uses your current stage. You can keep surfing while it searches.
Try Garden 5 to see several transfers. It doesn't need a demo or an online
account. A search is local to this game and is discarded when you change maps.

* Follow arrows from the amber approach. **JUMP** marks takeoff, **START** is
  the timer line and white dots are ramp entries. Cyan trails are candidates;
  red crosses mark alternatives being dropped.
* A **green verified** guide was flown continuously by the movement simulation,
  then replayed from rest by the native checker. The animated dot shows its speed
  and position. The number is a simulated stage time, not a leaderboard entry.
* An **amber partial** guide only reached partway. It can help with the first
  ramp even when the search couldn't finish. A partial is never marked as a PB.
* Tap **Tab** again. **Pause**, **0.5x** and **Replay** affect the guide, not
  game speed or the player. **Practise** explicitly leaves your current attempt
  and starts a fresh unranked drill at the guided stage. **Hide** removes the
  line; **Cancel** stops a search. Select a different stage to replace a guide.
  The pinned menu also accepts Space (pause), M (speed), R (replay), P (practise)
  and H (hide/cancel). These controls don't replace movement bindings in play.
* The console equivalents are `surfline`, `surfline 5`, `surfline pause`,
  `surfline slow`, `surfline replay` and `surfline off`. The guide uses the HUD;
  leave `cl_drawhud` on. There is no playback or steering of your character.

Finder is experimental. It uses known, pinned maps and their local zone files;
bonuses aren't supported. Use the original lowercase `<map>.bsp` in the same
`maps/` directory as `zones/local/<map>.json`. The engine runs a separate copy of itself without a
window or network session. The guide carries positions and speeds, not commands.
Its launch is limited to one actual takeoff through departure, with no landing
back on the pad. This doesn't change human movement rules. A verified line may
be difficult for a human, and the search is not guaranteed to find the best line
or any finish. See [search details](tools/surflab/SOLVE.md) and [recording
comparison](tools/surflab/FINDER.md). Build the current desktop with `./wosnext --build`
if you're still running an older executable.
