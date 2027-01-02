# World of Surf Next · v0.1.0-alpha.7

Download the Windows x64 ZIP or Linux x86-64 tarball on the [release page](https://github.com/ProtoAus/WOS-Next/releases/tag/v0.1.0-alpha.7), not GitHub's automatic source archive. Extract **everything** into a new writable folder. Do not unpack over an existing installation. Use a current Vulkan graphics driver. The Windows binary is unsigned.

- **Windows 10/11 x64:** open `WOS-Next.exe`. Keep both DLLs beside the EXE. Use a local NTFS directory. A console window is normal. For offline play, open a terminal there and run `.\WOS-Next.exe --offline`.
- **Linux x86-64:** run `./wosnext` from the extracted directory. Requires a modern glibc desktop (target: Ubuntu 24.04+), Vulkan and the runtime packages in `LINUX.txt`. Run `./wosnext --offline` to play without the network.

Choose **Maps**, select a map and press **Enter** to download and play. No maps, game data from Valve, or private user data are bundled. Use only content you have the right to play. If the catalogue or a map is unavailable, put a trusted `.bsp` in `maps/` and press **F5**. Press **Tab** for records, **F6** for SurfLab or **Esc** for the browser. A controller or a Steam Deck works as it is, see `CONTROLLER.md`. See `MENU.md` and `SURF-FINDER.md` for more. These are developer guides and describe optional features and helpers that may not be present in a portable package.

## Tournaments

Open **Tournaments** to host a knockout cup for 2 to 8 racers, join one or watch. Everyone in a cup needs this version or a newer one. Players with an earlier download still meet you in the ordinary lobbies. On the bundled server every time is checked by the server itself. If your game crashes or you lose the network, start it again and you are back in your seat. See [TOURNAMENTS.md](https://github.com/ProtoAus/WOS-Next/blob/main/TOURNAMENTS.md).

**BattleSurf** and **BombSurf**: open **Lobbies** and pick one of the two entries at the top. The game offers to download the Courtyard map if you do not have it. Up to 12 riders each. These also need this version or a newer one, and show **Unavailable** on servers that do not offer them.

On the bundled server tournaments count: **Rankings** shows ratings and medals. Guests can change their name there.

## First start

The game asks once for a name that others see. Press Esc to play as a guest. No account, Steam login or sign-up is needed. Maps, Story Mode and Events also work while the lobby server is away. Clean finishes earn Story and Events medals on your PC.

Many maps use textures, models and sounds from **Counter-Strike: Source**. The game finds them by itself if you have it in Steam. Without it those maps are playable too, but look plainer.

## Updates

Since v0.1.0-alpha.5 the game keeps itself current. It looks for a new release when it starts. If there is one, it downloads it, restarts and you are back in the menu a moment later. If a release comes out while you play, it is downloaded in the background and a small note appears in the corner: press **F8** to restart into it on the same map, or just play on. Then it is installed when you close the game.

Only the program files change. Maps, settings, saves, runs and screenshots stay as they are. Updates are signed, and a version that does not start on your computer is taken back by itself. Enter `cl_autoupdate 0` in the console to turn this off. `--offline` does not look for updates either. Coming from v0.1.0-alpha.4 or earlier, download this version by hand once: extract it into a new folder and move your `maps`, `cfg`, `saves`, `runs` and `screenshots` folders over.

## Online play and privacy

A normal launch contacts WOS services and automatically joins the configured multiplayer relay as a guest. Others in the directory can see presence, current map and global chat; matching maps can share movement. Steam linking is **not** required to play. If you choose **Link Steam** on the Account page, recordings of your clean best times (map, route, clock and movement commands) are sent to World of Surf, checked there and shown on the public boards under your Steam name. Before that, none leave your computer, and `run_send 0` stops it. It also asks GitHub for the newest version, like opening this page in a browser. A server with rankings keeps your name, your tournament results and your linked account handle, or for guests a code that only means something on that server. `--offline` disables network features. Never redistribute your working game folder: it can contain private settings, demos, chat logs or credentials. Share the original download instead.

The binary downloads include only the public guest profile (endpoint, guest marker and pinned certificate). `--check-online` checks admission and immediately leaves without sending movement. The server's certificate is valid until **1 January 2037**. It was renewed with the same key, so earlier downloads keep working too. Do not bypass certificate checks. The source bundle intentionally does not install a profile.

**Preview limits:** The Windows client is cross-compiled and tested under Wine, not certified on native Windows. It supports guest profiles only; private room credentials, Linux Steam helpers, ranked upload helpers and the public TAS web helper are unavailable. On Linux, **F11** can show the linked account and multiplayer identity separately. Automatic linked seats require a separately configured Linux sender and a supporting host. Neither is provided by this download; expect to join as a guest. Some account and public TAS features on Linux require separate Python, WebKitGTK and Steam setup. Local surfing and SurfLab searches do not need those helpers.

## Corresponding source

The tagged sources build both downloads. Use the separately uploaded **full source** asset for the locked crate sources, dependency archives, licence files and build scripts. See its `BUILD.txt`. The game sources retain their original GPL-2.0-or-later licensing. The combined binaries are distributed under GPL version 3, exercising the later-version option, with third-party components under their respective terms. See `COPYING-GPL-3.0.txt`, `NOTICE` and `licenses/`. Provided without warranty.
