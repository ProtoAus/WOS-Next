# World of Surf Next

A standalone surf game for Linux. Run `./wosnext` and choose **Maps**. Search Surf or Bhop and press Enter to download an enabled build and its available timer. **Tab** opens the leaderboard. `./wosnext --offline` keeps play local.

The launcher enables the public catalogue, leaderboards and map art for ordinary play when libcurl (7.85+), json-c and libjpeg development packages are installed. Manual Cargo builds need `--features menu-web`. You can also install your own trusted `.bsp` files.

For multiplayer, run `./wosnext` with a bundled guest profile or select a trusted relay once with `./wosnext --set-online /path/to/profile`. The next launch connects automatically. [Server setup, chat, public WOS profiles and map selection](MENU.md#play-with-other-people). No relay is bundled with the source code.

For a resumable free-camera tour of your maps, run `./wosnext --photo-queue`. Click or press F9 to save a clean 3840×2160 PNG and load the next map. [Photo queue, review gallery and retakes](PHOTOS.md).

For [enhanced offline practice](tools/surf-trial/README.md), run `./wosnext --practice surf_anubis` with a reviewed map installed. The Linux launcher uses the new movement by default for plain `--practice` sessions. These sessions are unranked: no recordings or submissions, and saves last only until you leave the map. For standard movement, persistent saves and recordings use `./wosnext --standard --practice surf_anubis`. Normal launches and multiplayer are unchanged.

## Build on Linux

Install Git, Rust with Cargo, Python 3, GCC, GNU Make, binutils and `glslc`, plus the development packages for SDL3, FreeType, libpng 1.6, libzip, liblzma, zstd and zlib. Native builds use `ccache` for C when installed unless you set `CC`.

```sh
git clone https://github.com/ProtoAus/WOS-Next.git
cd WOS-Next
cargo build --release --locked
```

For repeated edits, `cargo build --profile iterate --locked` reuses optimized Rust code and writes to `target/iterate/` without replacing the release build.

[Menu and controls](MENU.md) · [Rooms and live sessions](rooms/README.md) · [Record and verify runs](REPLAYS.md) · [Patch notes](CHANGELOG.md)

[GPL v2 or later](LICENSE) · [Third-party notices](NOTICE) · Not affiliated with Valve.
