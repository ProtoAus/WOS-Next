# Map photography

```bash
./wosnext --photo-queue
```

Fly the camera to your favourite angle. **Click once or press F9** to render a clean, native 3840 × 2160 PNG, check it, and move to the next map. Nothing in the interface, including the grid, button or normal HUD, appears in the photo. The window shows the 16:9 framing even on a different aspect display. You don't need a 4K monitor. This standalone mode does not join rooms, record runs, or upload anything.

## In-game checklist

**Already in the game?** Press the backtick key (\`) to open the console, type `photos` and press Enter. The checklist uses the same window and starts with your installed maps. Escape from the initial list or camera returns to the game without reloading your map. From a camera, Tab opens the list and Escape in that list returns to the camera. F10 leaves photography even with the list open. Close the actual window to exit the game.

- `photos online` includes the hosted catalogue on a `menu-web` build. Starting a shoot in that list allows missing builds to be downloaded and installed as you reach them. `photos` alone never fetches them.
- `photos drafts` opens the separate automatic queue for installed maps. Opening a row starts automatic shooting from it; it never approves a take.
- Finish or restart an active timed run, stop playback or capture, or leave your active multiplayer room first. There is no need to restart the game.

Press **Tab** during a shoot, or open the list directly with `./wosnext --photo-queue --review`. Add `--menu-web` for the full catalogue. Rows follow the shooting order: installed maps first, then hosted builds, alphabetically in each group. Green **COMPLETE** means a saved take matches the current file. Select a row to see the last preview, then **Retake selected** or **Open selected**. A changed map may still have a previous preview, but is pending again.

- **Next unfinished** (N in the list) opens the first unchecked row, including any you skipped before. If that's the camera you already have, it returns without reloading. Single click selects; double-click or Enter opens. The wheel, arrows, PgUp, PgDn, Home and End navigate. Tab or Esc closes the list; F10 exits the session.
- Opening the list pauses automatic drafts. An unchecked row with a draft shows that image as **Draft only**, without counting it as approved. Draft mode shows **DRAFT**, never **COMPLETE**. Use `--review --drafts` to inspect that separate queue. When shooting manually, tap Tab during a save to review the new picture as soon as it's verified.
- The GPU must render a separate 4K frame and copy it to the CPU. Encoding, verification, file writes and gallery updates run on one worker while the window processes events. Lossless PNG uses a fast setting that can produce larger files. Don't force-quit while saving: Esc finishes the current write before leaving. The terminal logs render/readback and total capture times separately.

## Controls

| Key | Action |
|---|---|
| Mouse, WASD | Look and fly |
| Space / left Ctrl | Up / down |
| Left Shift / left Alt | Fast / precise movement. Alt also slows the mouse. |
| Wheel | Zoom (35–115° FOV) |
| Q / E | Previous / next available map viewpoint |
| R | Reset to the first viewpoint |
| G / H | Toggle thirds grid / hide all guides and text |
| Tab | Open or close the photo list |
| Left click / F9 / Enter | Save one 4K take and advance |
| N | Skip for this session; the map remains pending |
| Backspace | Return to the previous map in this session |
| F5 | Retry a failed load or download |
| Esc / F10 | Leave. Run the command again to continue. |

The first brief moment after a switch ignores shutter presses. A failed write leaves you at the same camera. Avoid closing the game while a large image is being written.

## Your queue

- **Installed maps**: `./wosnext --photo-queue` lists separate builds separately and skips your completed photos. It doesn't use existing website artwork to mark your work done.
- **Include hosted maps**: `./wosnext --photo-queue --menu-web` starts with installed files, then downloads eligible missing builds one by one through the normal verified installer. This is explicit permission to fetch the maps, which stay installed. Budget space for both maps and PNGs. There is no background batch download.
- **Dry run**: append `--list` to see `DONE`, `NEXT` or `GET` without opening a window or downloading BSPs. With `--menu-web` the list fetches only the public catalogue.
- **Retake or start with one**: `./wosnext --photo-queue --map surf_anubis`. Starts at the last matching camera when possible and writes the next take; it never replaces the previous one. A new BSP timestamp or size puts an installed build back in the queue. The exact BSP digest is stored with each take.

## Review or use automatic drafts

Open `shots/map-photos/index.html` locally to review the latest take per map. Refresh after a session. Click an image for its original. The master, small preview and camera details live together under `shots/map-photos/<map>/take-0001/`. A portable build uses `screenshots/` instead of `shots/`. Back up the full folders; they are also the checklist. Only a complete take counts. There is no cloud sync or publishing step.

**Building from source?** In portable mode the launcher saves photos beside the executable, normally in `target/release/screenshots/`. Copy that directory outside `target/` before running `cargo clean`, which would delete both the originals and your queue progress.

Optional: `./wosnext --photo-queue --drafts --map surf_anubis` tries one automatic angle. Omit `--map` to tour **all installed maps**. This runs a visible GPU session, not a background job; use Esc to stop. The engine uses the map's normal spawn resolver (including supported spawn teleports and certain fixed showcase cameras), then its first available viewpoint, then the origin as a last resort. It raises the camera 64 units, keeps the starting angles and uses 95° FOV. It does not score composition or check that the view is unobstructed. Drafts can face walls. They go to a separate `photo-drafts/index.html` and never complete the manual list. The next manual session uses the matching draft camera when there isn't an approved take. Click to accept, or move first and shoot again. No map is uploaded or used as public artwork automatically.
