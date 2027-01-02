# World of Surf Next — patch notes

## v0.1.0-alpha.8 — Official times and solid ground

- **Your times on the official World of Surf boards**: choose **Link Steam** on the Account page and sign in once in your browser. Your clean best times of surf maps then go to the official boards by themselves, main, stages and bonuses, including the ones you recorded since v0.1.0-alpha.6. The server flies every recording again before it counts, and the game tells you your rank. They count for Story and Events there too. Nothing is sent before you link. [How it works](MENU.md#times-on-the-official-world-of-surf-boards).

- **Maps that give you a name**: many maps quietly call you something on the way, for example after a stage, and use it to decide where a teleport takes you. That works now on about 75 installed surf maps. Stages lead on instead of back (LT Unicorn, Parc Colore), shortcuts and wrong turns send you back as the map wants (Cement, Monolith, Forgotten), and LT Unicorn's bonuses 1 and 4 start on their floor. Checked against 258 real Momentum runs. On a few maps, such as Bossfight, Chaos and Kitsune, names also come from buttons or doors; there these teleports stay off as before. Runs on maps with such teleports are recorded again, under rules of their own. All other recordings stay valid.

- **Solid ground**: terrain on your own maps is solid now, as in Momentum. Before, it only held you from above, so a ramp could catch or drop you where Momentum lets you glide on, for example on 666, Vegetables, Nyx and Boreas. Compared with 189 real Momentum runs, 71 places are right that were not, and none got worse. Recordings from before stay valid and are judged with the old ground.

- **Tournaments** need this version: the server judges with the solid ground too. Older games stay in the lobby and see tournaments again after their update.

## v0.1.0-alpha.7 — Slides and round endings

- **Slides**: land from a booster or a fast ramp and your rider slides side-on with sparks and a scraping sound, then runs on as they slow down. Ducked, it is a baseball slide. Fast running looks better too: longer steps, and legs that no longer trail behind.

- **BattleSurf and BombSurf**: no more freeze after the last knockout. Whoever is still standing keeps moving until the next round, can swing for show and pick up a stick to keep. Balls in the air fly on and hurt nobody. Only those who are out see the replay of the last knockout.

## v0.1.0-alpha.6 — Controllers, Steam Deck and easier first steps

- **[Controllers and Steam Deck](CONTROLLER.md)**: plug one in and play, menus included. Every window can be used without a mouse and shows the names printed on your controller (Xbox, PlayStation, Nintendo, Steam Deck). D-pad: save, load and step through saves. LB and RB: turn. Right stick: look.

- **Strafing with a stick**: in the air the left stick is a D-pad. A crooked push still gives a full strafe, forward does nothing, and only the bottom middle brakes.

- **Controller tab** in the key bindings: look and turn speed, dead zones, strafe and brake zones with a live picture of both sticks, and every button. It opens by itself when a controller is connected.

- **Steam Deck**: fills the screen at its own resolution, and Steam's keyboard opens where you can type.

- **Your name**: the first start asks once what others should call you, and uses it in lobbies, tournaments and beside your times. Esc plays as a guest. Guests keep the same number from now on.

- **Medals from your own times**: every clean finish on your PC now counts for Story Mode and Events, including the ones you already have. Chapters open with them.

- **Play without the lobby**: Maps, Story Mode and Events work while the lobby server is away, and losing the connection no longer stops your run. The game goes back in by itself and says so. If the lobby is full or your version is too old, it tells you.

- **No more pink maps**: without Counter-Strike: Source, missing textures look like plain concrete, brick, wood, metal and so on, and the game says once how to get the real ones.

- **Recordings for everybody**: the best of each route keeps the inputs it was made with, so that it can be checked later. They stay on your PC.

- **Esc** in the first menu asks before it ends the game.

- **[SurfLab](SURF-FINDER.md)**: **Deep** works out a way through the map first and then looks for a line along it, from a standing start and without recordings. It now finishes Main on Demise and Sandtrap2 and Sandtrap2's Bonus 4. It takes up to twelve minutes; plenty of maps still only get a partial line. Timed results are kept on your computer: **Load** shows them again, **Resume** keeps searching. Guides look where they are going and steer with left and right.

- **Teleports**: `trigger_teleport_relative` works, which 15 surf maps such as Excavation, Sodacity, Dune and Crucible use, and so do Momentum's own teleports, as on Colin Blaster, including those that lead back to the last progress trigger. Runs on these maps are recorded under rules of their own; recordings of all other maps stay valid. Teleports that depend on a player's name are still missing.

- **BattleSurf and BombSurf**: you no longer have to look at the bomb to hit it, anywhere in the half in front of you will do. A hit you hear is a hit, also right as your last swing ends. The replay of a knockout runs smoothly, and so do the turn keys. Dizzy riders sit down with spirals for eyes and birds round the head, a fire ball is a baseball on fire, and every round starts on a clean map. The timing bar for tosses is gone.

- **Hit boxes** are bolder, with a list on the screen that says what each colour is. Balls no longer have a green one: it was how close a bat had to come, not the ball's size.

## v0.1.0-alpha.5 — Rankings, updates and livelier matches

- **[Rankings, medals and ratings](TOURNAMENTS.md#rankings-medals-and-ratings)**: tournaments on a server that checks the times now count. The winner gets gold, in larger fields there is silver and bronze, and everybody gets a rating that moves with each tournament. Open **Tournaments → Rankings**. Guests keep their results too and can choose a name.

- **[Updates by itself](RELEASE.md#updates)**: a downloaded game looks for a new release when it starts, installs it and comes straight back. While you play, a small note in the corner offers it: **F8** restarts into it on the same map. Maps, settings, saves and runs are not touched, and a version that does not start is taken back.

- **BattleSurf and BombSurf**: a bat now really hits the body, and it flies from where it was met. Hit balls curve towards whoever you aimed at; fire balls fly 30% faster than baseballs and curve harder. New: both teams with portraits at the top of the screen, who the bomb is after and who hit it last, a score board for teams and one for free-for-all, your balls at the bottom left, and a light on sticks and lances to pick up. The bomb's distance is no longer shown. Both modes need this version; older ones show them as unavailable.

- **Hit boxes**: `hitboxes`, or *Hit boxes in matches* under F3, shows what hits, what can be hit, what stops at walls and what you touch to pick something up.

- **Riders**: standing surf has the posture of the original game, and stances blend into each other more slowly.

- **Recordings**: runs on maps with "direction of travel" speed pads are recorded again, under rules of their own. Recordings of all other maps stay valid.

- **Light**: maps with several light layers, such as Courtyard, now have their sunlight and its shadows.

## v0.1.0-alpha.4 — Tournaments

- **BattleSurf and BombSurf**: two arena modes on Courtyard, pinned at the top of **Lobbies** when the server offers them. Bats, fire balls and lances in one, a bomb that hunts whoever it was sent after in the other. Up to 12 riders each, teams or free-for-all. See [rooms/README.md](rooms/README.md#battlesurf-1-and-bombsurf-1-courtyard).

- **Speed pads** (`trigger_setspeed`) now follow the map's own settings. Pads set to "direction of travel" push you where you are already going instead of along one fixed axis. Runs on maps with such pads are not recorded for submission until the replay rules are raised.

- **[Tournaments](TOURNAMENTS.md)**: host a knockout cup for 2 to 8 racers from **Tournaments**, pick the round length and tiers, ban and pick maps, and watch the others when you are out. A server can check every time by simulating the runs itself. Crashed, rebooted or lost the network? Start the game again and you are back in your seat with your times.

- **Linked accounts**: F11 now has Records, Profile, Items and Friends. Browse more than 5,000 original times, see published progression and manage supported equipment on participating hosts. Optional linked lobby matching uses short-lived seat labels, not display names.

## v0.1.0-alpha.3 — Windows and Linux preview

- **Windows x64**: first portable cross-build with map browsing, protected file creation, Vulkan rendering and pinned multiplayer guests. No native Steam account, competitive submission or public TAS helper support in this Windows preview. See [RELEASE.md](RELEASE.md).
- **Rooms**: retain QUIC and the pinned certificate on Windows network providers without optional UDP control messages.
- **Linux x64**: prebuilt desktop and bundled SDL, JPEG and ZIP runtimes; no compiler required.

- **Steam-linked multiplayer**: on supported Linux installations the lobby uses your linked account automatically. F11 shows your room identity and can retry with Refresh. Hosts can enable the local account resolver without changing WSR6 or replacing existing guest profiles.

- **Automatic submissions**: with a configured sender, timed local layouts can now submit clean and segmented bests for separate Next replay checks. Only exact builds enabled by the server are sent. No change to native course pins, original WOS rankings or TAS consent.

- **Maps and times**: ordinary launches open the public catalogue when web support is built. Solo starts in Maps. Get & play supports Surf, Bhop and their editions, including local timers on zoned maps beyond the six verified courses. Tab preloads the original WOS ranked board, separate from your local times. `--offline` skips the network.
- **Rooms**: `--no-sound` no longer skips a configured Internet relay. Operators can run the authenticated relay behind IPv4 port forwarding. The portable archives include a public guest profile; source builds require a separately supplied trusted profile.

- **Surface sounds**: footsteps, jumps and hard landings now follow the floor material and water depth. Walls and ramps have distinct wood, metal and concrete sounds. Clips are preloaded and contact checks use the collision tree, not a scan of the map.

- **[Public WOS TAS](SURF-FINDER.md#post-a-public-tas)**: use **Post to WOS** after a Main, Stage or Bonus finish. Confirm on WOS with Steam. Tap Tab → **WOS TAS** for published runs and click a time to replay it with the demo controls. Player times stay separate.

- **[SurfLab](SURF-FINDER.md)**: press F6 or enter `surflab` to try the main course, a stage or a bonus. Tab stays focused on times. Playback controls hide when idle. Watch an animated rider, switch to the bot’s first-person view, or fly the camera yourself. Green means a replayed finish; amber means a partial route. **Play** returns to your rider; **Practise** starts a fresh unranked drill.

- **Rider motion**: walking follows distance travelled, feet step through turns and adjust to uneven ground, and jumps ease into a taller surf stance. Duck to brace low. Normal jumps no longer end with a landing thump. Crash playback is interpolated and stays on the wreck through map-triggered resets until a fresh press.

- **Offline play**: pick an installed map with **Browse maps → Play offline**, even with no lobbies. The map, route and player filters have more space around their buttons.
- **Camera**: `thirdperson` follows your rider, `freecam` lets you orbit and `freecam front` faces the visor. A hard crash pulls back to the wreck until you press a key. Use `firstperson` to reset, or `rider_crashcam 0` to disable automatic changes.
- **Movement sound** is on by default. Local Steam mounts supply footsteps, impacts, ramp scrape, wind and strafe effects when available. The clips stay in RAM. `--no-sound` skips audio entirely.

- **RagMan crashes**: hard impacts can now break an arm, a leg or the helmet loose. Pieces collide with nearby map surfaces. Short electrical arcs bridge the gaps, oil spreads on the ground and `--sound` adds metallic impacts and electrical snaps. Try **F4 → L → K** in the [Rig Lab](MENU.md#rig-lab). `rider_breakage 0` keeps the joints together.

- **Rewind and recovery**: T asks before interrupting a clean run or stage, even when it would show the previous try first. Practice-only saves stay untimed after reopening. Crash recovery follows a rewind or load and keeps stages completed on the checkpoint tick.

- **[SurfLab](tools/surflab/README.md)**: inspect ramp entries and exits in a stage recording and compare alternative lines with the new optional offline Linux tool.

- **Maps and photos**: install eligible maps from the browser and type `photos` in the console to review the [photo queue](PHOTOS.md), retake a shot or jump to the next unfinished map. Clean 4K photos now save faster in the background. The console prompt sits closer to the text. The updated menu adds native icons and clearer rider controls.
- **Rendering**: improved sky filtering, foliage edges with multisampling and rider effects on ramps.
- **Weekly events**: finishes, saved times and recording cleanup now use the same Monday 00:00 UTC cutoff. Developers can check the event, profile, save and input rules together with the [optional Rattle runner](verification/rattle/README.md).

- **Practice saves**: retrying a failed overwrite no longer risks pairing your last good save with the wrong recording. If another game changes that save, reopen the map before replacing or deleting it.

- **Story Mode and Events**: an older public result can no longer clear a newer rider on the other tab. Newly linked profiles still waiting on scores retry after two seconds instead of inheriting a long delay.

- **Faster map loading**: the game reuses lighting calculations without reducing lightmap resolution or colour precision. On larger compressed maps it can prepare assets while unpacking lighting. On systems with at least 8 GB of usable RAM, the game now keeps unpacked textures and lighting data for map revisits. The caches grow only as needed and release data when memory runs low. Set `--vtf-cache-mib 0 --light-cache-mib 0` to turn both off.

- **One map, two builds**: Maps groups linked Momentum and CS:S versions together. Momentum is selected by default unless only CS:S is installed. Switch beside Play or press Ctrl+Left / Ctrl+Right. Times and lobby joins still use the exact build.

- **Story Mode and Events**: earn medals on the six timed courses and take on a new set of weekly challenges. Clean finishes count straight away, even while older times are loading. With `--menu-web` you can also view the original WOS ladders and public profiles. Those results stay separate from your Next times. See [Story Mode and Events](MENU.md#story-mode-and-events).

- **Browse and join maps** from the [native menu](MENU.md). Lobby players on matching maps can see one another, chat and change their robot colours and equipment. Update the directory relay and clients together (WSR5). Classic practice rooms still use WSR1.
- **Rider** (F4) includes a rig viewer, two-handed equipment, animated hit volumes, foot placement on uneven ground, surfing and airborne poses, and optional Box3D crash effects. These are cosmetic and do not change player collision or replay timing.

- **Your group's board gets your new best times by itself**, if you want that. Put your group's `sender` program beside `runs/`: after a finished run or stage the game starts it in the background and shows on the screen what it answers, for example that your time was confirmed. Without that file nothing is sent, as before. `run_send 0` stops it. See [Send times to a group by yourself](REPLAYS.md#send-times-to-a-group-by-yourself).

- **Live run test** (optional Linux client). With a trusted operator's session invitation, you can restart on Anubis or switch between the main run and individual stages without relaunching. Each fresh start shares movement inputs and each clean finish gets a separate local recording. A lost connection leaves practice running. One-attempt invitations still work. Normal rooms and offline play don't send these inputs. See [Repeatable invited sessions](rooms/README.md#repeatable-invited-session).

- **Invite friends to Anubis practice** (optional Linux build). See each other as coloured figures and type `say` in the console to chat. Run the room on one computer or a private LAN. The room shares poses and chat, not inputs or saves. You can keep surfing and recording if it goes offline. See [Practice rooms](rooms/README.md).

- **Saves are exact after a restart too.** Until now a save made while the map was still pushing you could fly on differently after you had quit the game: 30 u/s instead of 3500 in the worst case. Saves you already have get this as well, if their recording is there.
- Saving no longer waits for the disk. "Saving #1" becomes "Saved #1" when it is really there, and if it cannot be written you are told. Saving over an older save keeps the old one until the new one is whole, even if the power goes in between.
- **Check a run with saves and rewinds**: `--export-run RUN.run NEW.wosc` turns a finished main or stage run into one unbroken line of input for `wos-check`. Loads and rewinds leave no trace in it: it is flown again in one go from the start, and only written if every tick is the same. The run has to begin at a restart, so press restart before a run you want to check.
- Runs of up to four hours can be exported and checked that way, before it was 15 minutes. For more than 15 minutes give the checker the higher limit: `wos-check --job MAPS RUN.wosc 960000`. Files exported earlier belong to the earlier version, so export them again from the saved run. From now on they only become invalid when the movement, the timer or the format really changes, and `wos-check --job` says in a word why a recording was refused.
- Runs on surf_boreas, surf_demise, surf_tensor2, surf_null and surf_garden can be exported and checked as well, before it was only surf_anubis. Files exported earlier stay valid.
- Stages count for the check however you flew them: one after another without a restart, after a fall that put you back, after a stage retry, or on the way through a whole map, also when you gave that run up later. `--export-run RUN.run NEW.wosc --stage 2` takes stage 2 out of a longer run. Files exported earlier stay valid.
- Fixed: `--export-run` refused a good run if the mouse moved in the moment after the restart.
- Fixed: a stage flown on its own was saved again and again for as long as you stood in the start box after it, and the copies could push older runs out of the list. Now it is saved once.
- **Local replay checks for surf_anubis**: `--capture-main` and `--capture-stage` record your controls from the start of a run or stage. The optional `wos-check` tool plays them back without opening a window and checks the finish time. This is separate from practice saves and the leaderboard. Nothing is uploaded.

- **Rewind goes through the whole run** (`rewind`, key T unless you use it for something else). The game waits, a green line shows where you flew, and your strafe keys go back and forth in time: slowly at first, faster the longer you hold them, also across loads and earlier stages. **Enter** lets you play on from the moment on screen at once, with the keys you are holding. It also makes a save there, so your load key brings you back to it. The save key makes a save and stays in the rewind. Esc, or the rewind key again, goes back to where you were.
- Just failed or restarted? The rewind key shows the try before the new one; press it again for the other. In a clean run it asks once, because rewinding makes the run segmented.
- **Save or play on in any replay**: Enter plays on from the moment on screen, the save key keeps it as a save. From your own runs you go on with a segmented run; from someone else's, or one recorded with an older movement, it is practice and gives no time.
- **Demolines**: right-click a time in the leaderboard and choose "Show demoline". The way of that run appears in the world, from one second behind you to four seconds ahead, and follows you as you fly. Up to 8 at once, coloured from green for the fastest to red for the slowest, each with its place and player. The same menu hides them again.
- **Signs and speeds on the lines**, as in World of Surf: jumps, landings, leaving a ramp, highest and lowest points and loads each have a sign, with the speed (`701 u/s`) and the energy (`E -28`) there, and what boarding a ramp cost (`boarding dE -3`). They are on demolines and on the green line of a replay or a rewind.
- Maps lit by real-time lamps (`light_rt`, `light_rt_spot`, made for Momentum Mod's engine) are lit as they should be: every lamp shines on walls, floors and models, with its own colour, reach and cone. Until now such maps were plain grey. Each pixel looks only at the lamps that reach it, so hundreds of lamps cost little. Lamps in these maps throw no shadows.
- In those maps every model is on the graphics card once, however often it stands in the map. Models far away are drawn with fewer triangles. These simpler shapes are made while the map loads, on all cores, and are chosen so that the difference stays below half a pixel. What lies in complete fog is not drawn at all.
- Models no longer pop in and out of view. On maps with real-time lamps the map's own table of what can be seen from where is not used, because it leaves out towers in plain view. On all other maps the game works out for itself which areas a model reaches into, where the map's list leaves some out.
- Fog that changes with the way you look (`fogblend`) does so in those maps, and the sky is in it too.
- In those maps the parts that belong to the way through work in Free play: lamps that switch on, off or change colour, a lamp that you carry, walls and lights that ride on tracks, things to collect, and gates that open for whoever has them all. Restart puts everything back.
- Water reflects the real scene, including what is off screen or behind you: the level is drawn once more from below the water, at half size and only where water shows. By default that happens up to 144 times a second (`r_waterrate`, 0 for every frame). In between, the last picture is shifted by its own depth as you move. `r_waterreflect` 0 goes back to on-screen reflections, 1 follows the map, 2 mirrors all water and adds the 3D sky's models.
- One water level is mirrored at a time, the largest in view. Water hidden behind walls is not mirrored.
- Water costs less. To tint it by its depth, the game stores how far away the ground is. It does so once for each pixel instead of once for each sample, only around the water, and not at all when no water is on the screen. On surf_anubis frames with water in them are 0.06 to 0.1 ms shorter.
- What you see through rippled water is smooth, not grainy, most of all in the shallow pools of surf_anubis.
- Cubemap reflections now fit the room they were taken in, so they stay in place on floors and walls as you move. The size of each room is measured while the map loads. Cubemaps without a clear room stay as they were. `r_cubeparallax 0` turns this off.
- The sea in a 3D sky no longer turns white.
- The mouse is read as late as possible before each frame. Finished frames no longer wait in a queue behind others, at the same FPS and on any graphics card: a movement is in the picture about 40% sooner without a frame cap, in less than half the time when the card is at its limit, and with vsync on it reaches the screen more than a whole refresh sooner. `r_lowlatency 0` turns this off; 2 draws only one frame at a time, a little quicker still for 10 to 30% fewer FPS.
- `fps_max` keeps an exact beat. 300 is 300 and no longer 298, and a late frame doesn't move the ones after it.
- `--late-input` is gone: `r_lowlatency` does more and is on by default. `--profile-frames` also reports how long the picture of a mouse movement takes on NVIDIA cards.
- No more dark patches in water seen from above. A pool has one face for the view from above and one for the view from below; each now shows only on its own side.
- Models on surf_anubis are as bright as in World of Surf 0.2.22. Lamps that fade slowly with distance were counted as if they faded fast, which left models in some rooms up to 30% too dark.
- Icicles and other refracting models no longer look inside-out, and no longer vanish behind a glass ramp they hang in front of. They keep depth like solid models and are drawn before everything else that is see-through.
- Models show only their outside, as in Source, unless their material says `$nocull`.
- Light beams made of particle ribbons (the end of surf_boreas) have no lines across them from a distance: one picture runs along the whole beam, at the size its author set.
- **Edit HUD** (`hud_edit`, F3 in the map picker, or a key you set): one switch for each part of the HUD, and a few settings behind the arrow where they are useful. Drag a part to move it, right-click to put it back, "Reset all" for everything. Settings that are not in the menu are still in the console. The crosshair, FPS, net graph and frame graphs are switched there too: `hud_crosshair`, `cl_showfps`, `net_graph`, `r_frametime`.
- Parts snap to the edges and corners of the screen, to its centre and to each other; hold Shift to move freely. A part at an edge stays there when the window changes size. The timer shows its split above itself at the bottom of the screen.
- FPS, net graph and frame graphs can be moved too while they are on: `hud_fps_x`, `hud_net_x`, `hud_frametime_x`, `hud_budget_x`, `hud_pipeline_x`, and the same with `_y`. No part of the HUD can leave the screen any more.
- Practice saves stay on disk, up to 200 for each map. 1 saves, 2 loads and holds you there until you let go, 4 removes. Z opens the save window at the left edge: 1-8 and 0 belong to it while it is open, and you keep playing. Existing binds on these keys stay as they are.
- A save keeps position, speed, view, duck, run time, stage and the line flown to it. A load is exact to the tick, also in the middle of a boost and after you have quit the game: the last part of the recording is flown again, usually in a thousandth of a second. If that is not possible, because the recording is missing or the movement has changed, the game says so. The world shows the line to the selected save and, fainter, your last try from it (`save_line` 0, 1 or 2).
- **Tab** shows your own times on this map: main, every stage and every bonus, with player, time and date. Hold it for a look while you keep playing, or tap it to keep it open with the pointer. Left/Right picks the stage, S switches between clean and segmented times. `name` sets the name beside your new times.
- Click a time, or press Enter, to watch that run. Space plays and pauses, the timeline can be dragged, Left/Right jump 5 seconds, Up/Down change the speed, `,` and `.` go one tick. Hold the right mouse button to look around and use your movement keys to fly the camera; F goes back to the player's own view. A green line shows the way of the run (`run_line` 0, 1 or 2). The game waits meanwhile and goes on exactly where it was.
- Runs can take hours. The whole recording is kept, packed to about 50 MB an hour with an 8000 Hz mouse and less with others, and all saves of one run share it on disk. A long run starts to play at once, and a jump to any moment of it takes about a tenth of a second: the recording holds a snapshot for every minute, and the run is flown on from the one before that moment. The lighter parts of the timeline are prepared already. Recordings made before this have no snapshots; there a late moment still takes about 4 seconds for each hour before it. The green line is never cut short: from five minutes on, the parts further from the shown moment are fainter, and if there is more than fits on screen, the parts nearest in time are drawn. With `fps_max` set, preparing uses the time that would otherwise be slept away.
- The lines of replays and saves stay on the graphics card instead of being built anew for every frame, and a new save's line is cut up over several frames. Saving or loading with minutes of line behind you no longer holds up a frame.
- Times from an hour up read 1:02:52.110 everywhere.
- A run with a load or a `rewind` in it now gets a segmented time instead of none. The timer says SEGMENTED, and the list shows in how many parts it was flown. Stages count for themselves: one flown in a single go from its start zone is a clean stage time, also in a segmented or an unfinished run. Noclip, `setpos` and changed movement rules still give no time (PRACTICE). Watching a run in the middle of your own makes yours segmented.
- A crash or a power cut no longer costs you the run. From 20 seconds on, the run so far is written to disk every 5 seconds. When you open the map again, there is a new save where the run was last written, and stage times you already had are in the list. Going on from that save makes the run segmented, like any other load. Quitting, restarting or taking another map gives the run up as before.
- `savepos` and `loadpos` use the same list, so slots 1-8 are gone. They no longer need `sv_cheats`.
- Runs on the six timed maps keep their input in `runs/`, so that they can be watched and checked later: mouse movement, the keys that are bound to something, when, from which device, the models of the connected mice (never a serial number), and the view. The files stay on your computer, unless you set up a sender yourself. The newest 100 per map are kept, and the best 10 of each kind for main and every stage and bonus. Keys pressed in the console or a menu are never recorded. `run_record 0` turns it off: times then still count, but there is nothing to watch. `run_keep` writes the current try now, and `--check-run FILE` plays a recording again and says whether it gives the same run.
- **Alt+Enter** switches between fullscreen and a window.
- Key bindings: the rows are a little taller and the key buttons narrower. The rows for Toggle HUD, Toggle timer, Toggle input display and Rewind 3 seconds are gone. Keys you already gave them keep working, and so do the commands `cl_drawhud`, `hud_timer`, `hud_keys` and `rewind 3`.
- Lamp glows are no longer cut in half by the wall behind them. While a lamp is visible, its whole glow shows in front of the world. It fades out when something covers the lamp or the lamp leaves the screen.
- The map picker and key bindings are about half the size and show more rows. They share the console's title bar, text box, row and scrollbar style, and follow `scr_conalpha`, `con_radius` and `scr_conblur`.
- The timer is level with the FPS counter and frame graph. Saved settings that still have the old default height move with it; your own `hud_timer_y` stays. All HUD cards have the same background, corners and margins.
- The movement is the one of World of Surf 0.2.22 (P3046), in Free play too, with the same settings. The player's box meets brushes and props the way it does there, and up to 8 contacts count in one tick instead of 4. The eye goes down under a low ceiling. A ramp counts as a new board after 80 ms without one. Recordings made before this can still be watched: they are drawn from their stored path.
- All playable maps now use one Surf mover, including untimed Free play. Acceleration, jumps, ducking, ramp handling and noclip share the same rules. Map collision and trigger support still vary; the six reviewed revisions retain their native collision and practice features. Legacy v18/v24 inputs are diagnostic only: slope contacts, paths and teleports can change.
- Static prop lighting uses the P3040 lamp model at map load.
- Building needs no second download any more: `git clone`, then `cargo build --release`. The collision code of the six timed maps is part of this repository, cut down from 65,000 lines to 14,000, and the build uses all cores. The six maps play exactly as before.
- Fixed the Linux motion build for checkout and Cargo output paths containing spaces.

- Opposing movement and turn binds now use the most recent press. Hold A, press D, then let go of D to resume A. `cl_idrive 0` restores mutual cancellation.
- The first successful jump of a main or stage start releases W (or your other forward binds) after takeoff. Tap forward again to use it in the air. In untimed Free play this resets on restart. `run_prestrafe 0` disables it.

- Unprofiled local Source maps now start in untimed Free play, not a camera, regardless of their filename. Added standing and crouch collision for the supported legacy map. R restarts, V toggles noclip and `--preview` still offers free flight. Moving solids, complex I/O and full course progression are not guaranteed. Native practice retains its revision checks.
- Free play checks for a floor, headroom and teleport volumes before choosing a spawn. You can stand on terrain and on solid models, and bump into them, in their real shape. Collision queries now skip unrelated trigger volumes.
- Updated glass blending, model lighting near lamps and smoke on authored fires. `--profile-frames` reports individual waits and submission costs.
- Console, map list and bindings now share draggable, resizable windows and a title bar. Double-click to maximize or restore. Text uses the original WOS fonts at framebuffer resolution. Config saves omit redundant `bindslot` lines.
- Turn binds move the camera smoothly between fixed ticks. The strafe bar follows measured yaw travel and uses separate ground, air and ramp targets. Centered splits, top-left FPS, a stacked frame budget, frame-time lows and a roomier local tick display. Panels close the gap when FPS is off. `net_graph` shows IN on the left and OUT on the right. `hud_bg_alpha` adjusts HUD backgrounds independently of text and indicators.
- Updated prop lighting, glow sprites and proximity-driven portal materials. Added one-sided BSP rendering, distance sorting for visible translucent groups, and no world or sky fog outside valid clusters.

- Water, tinted glass, glowing signs, lamp sprites, detail pictures, blended ground and bumpy walls have new shading code. Deep water, coloured panes and distant lamps can look slightly different. Glowing signs without a scroll setting now stand still.
- OpenSSL is no longer needed to build or run. Maps and textures are identified by the same SHA-256 sums as before.
- Added copyright, licence and trademark notes, and the missing font copyright lines.

- `--trace` now records movement immediately before triggers in `logs/ticks-before.csv`. The existing `logs/ticks.csv` still records the result after triggers. Both files describe the same simulation steps, including teleports.

The two alpha builds below were private tests and have been withdrawn.

## v0.1.0-alpha.2 — Portable Linux build

- Extract `WOS-Next/` to a writable folder. Launch `wosnext` with no arguments to open the map picker. Put trusted `.bsp` files in `maps/` and press **F5** to refresh. No legacy client, map manifest or default map is required.
- Linux packages include fonts. Settings, cache, logs and F9 screenshots stay beside the executable, even when launched from a different directory.
- Supported maps open in free flight. Six reviewed BSP versions also support movement; matching zone files in `maps/zones/local/` enable timing. Use `--preview` to force free flight. Maps and Steam content are not bundled.
- Steam libraries are detected automatically. Missing external assets may leave placeholder textures. Use `--mounts` to check installed content.
- Map loading now skips repeated lighting calculations when nearby samples have identical colour and direction data. This reduces CPU work without changing lightmap precision.

## v0.1.0-alpha.1

### Controls

- Press **Esc → Key bindings** or **Esc → F2** to edit keyboard, mouse and wheel controls. The grouped list supports a primary key and two alternates per action, conflict confirmation, restore defaults and keyboard navigation. `keybinds` opens it from the console.

### Practice and HUD

- The timer now shows the current stage, checkpoints, previous stage time and cumulative split. Use `hud_timer` and `hud_timer_split` to adjust the display.
- `zone_draw 1` shows course boundaries. Filter by zone type, bonus or distance.
- Speed, energy and timer displays update on simulation changes instead of every render frame. Input indicators stay responsive between ticks. The network graph reports locally observed commands and movement updates, including lost time during stalls.

### Map loading and rendering

- Water uses scene depth for fog, checks refraction against nearby geometry and reflects on-screen surfaces. Missing off-screen detail still depends on the map's reflection probes.
- Fire, embers and smokestacks now animate on the GPU. Smoke follows the map's wind, spread, size, colour and opacity settings. These effects use procedural textures.
- LDR maps now retain 10 bits per lightmap channel without increasing atlas size. This improves low-light shading and directional detail. HDR maps keep their previous atlas encoding.
- Props use the model’s illumination point and account for lights blocked by walls. Subtle dithering reduces banding in dim rooms. Translucent glass no longer darkens the scene twice through a single brush.
- Unchanged HUD and menu frames reuse the previous overlay upload. Changing text or controls still redraws immediately.
- Vulkan now skips a full-screen copy when the window and rendering formats and sizes match. Screenshots and scaled windows keep the previous copy path.
- The optional Goose loader spreads large meshes across workers and removes per-mesh reduction buffers when calculating visible bounds. Rust remains the default.
- Interactive map switches keep the Vulkan device, window, pipelines and font. Shared textures can stay resident across levels. `--texture-cache-mib` sets the reuse budget (default 128, zero disables reuse). This is not a cap on total GPU memory.
- Map loading now parallelizes BSP decompression, lightmaps, visibility, prop geometry and embedded texture preparation. The default uses up to four CPU threads. Use `--load-threads 1` to compare with serial loading.
- Map switches check collision against the same BSP bytes as rendering before committing the new scene. A failed load keeps the old map and its practice slots. If new rewind storage cannot be reserved, movement stays available.
- Held controller sticks must return to neutral after loading. Changing window focus during a load no longer loses the controller's focus state.
- Fixed compressed static props near the end of a BSP being rejected when their decoded size exceeded the bytes left in the file.
- Steam archive indexing reuses a path buffer. Embedded assets still take priority over installed content.
- `--load-profile` reports loading phases, `--load-check` fingerprints the CPU scene, and `--materials` lists shader and parameter usage. The optional Goose kernels remain experimental; the default build uses Rust. See [loader checks](tests/loader/README.md).

### Known limits

- This is an offline development build. Practice support is narrower than map preview support. Visual matching and complete recorded-run verification are still in progress.
- Switching maps pauses simulation. Active and incoming scenes temporarily coexist, so a switch can use more memory than a fresh load.

## Earlier development builds

- Added the Escape map picker, console, Steam library discovery, BSP previews and six offline practice maps.
- Added practice slots, rewind, timestamped input, and optional controller and sound support (`--gamepad`, `--sound`).
