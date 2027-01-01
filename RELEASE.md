# World of Surf Next · v0.1.0-alpha.3

Download the Windows x64 ZIP or Linux x86-64 tarball on the [release page](https://github.com/ProtoAus/WOS-Next/releases/tag/v0.1.0-alpha.3), not GitHub's automatic source archive. Extract **everything** into a new writable folder. Do not unpack over an existing installation. Use a current Vulkan graphics driver. The Windows binary is unsigned.

- **Windows 10/11 x64:** open `WOS-Next.exe`. Keep both DLLs beside the EXE. Use a local NTFS directory. A console window is normal. For offline play, open a terminal there and run `.\WOS-Next.exe --offline`.
- **Linux x86-64:** run `./wosnext` from the extracted directory. Requires a modern glibc desktop (target: Ubuntu 24.04+), Vulkan and the runtime packages in `LINUX.txt`. Run `./wosnext --offline` to play without the network.

Choose **Maps**, select a map and press **Enter** to download and play. No maps, game data from Valve, or private user data are bundled. Use only content you have the right to play. If the catalogue or a map is unavailable, put a trusted `.bsp` in `maps/` and press **F5**. Press **Tab** for records, **F6** for SurfLab or **Esc** for the browser. See `MENU.md` and `SURF-FINDER.md` for more. These are developer guides and describe optional features and helpers that may not be present in a portable package.

## Online play and privacy

A normal launch contacts WOS services and automatically joins the configured multiplayer relay as a guest. Others in the directory can see presence, current map and global chat; matching maps can share movement. Steam linking is **not** required to play. `--offline` disables network features. Never redistribute your working game folder: it can contain private settings, demos, chat logs or credentials. Share the original download instead.

The binary downloads include only the public guest profile (endpoint, guest marker and pinned certificate). `--check-online` checks admission and immediately leaves without sending movement. This preview's certificate expires **31 January 2027 at 11:08 UTC**. You will need an updated trusted profile when the operator changes the pin. Do not bypass certificate checks. The source bundle intentionally does not install a profile.

**Preview limits:** The Windows client is cross-compiled and tested under Wine, not certified on native Windows. It supports guest profiles only; private room credentials, Linux Steam helpers, ranked upload helpers and the public TAS web helper are unavailable. On Linux, **F11** can show the linked account and multiplayer identity separately. Automatic linked seats require a separately configured Linux sender and a supporting host. Neither is provided by this download; expect to join as a guest. Some account and public TAS features on Linux require separate Python, WebKitGTK and Steam setup. Local surfing and SurfLab searches do not need those helpers.

## Corresponding source

The tagged game sources are based on `9af4d1d` plus desktop compatibility changes. Use the separately uploaded **full source** asset for the locked crate sources, dependency archives, licence files and build scripts. See its `BUILD.txt`. The game sources retain their original GPL-2.0-or-later licensing. The combined binaries are distributed under GPL version 3, exercising the later-version option, with third-party components under their respective terms. See `COPYING-GPL-3.0.txt`, `NOTICE` and `licenses/`. Provided without warranty.
