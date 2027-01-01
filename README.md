# World of Surf Next

A standalone surf game for Linux. Practise a route, race your best time or join friends on a private network. Bring your own trusted `.bsp` maps.

For multiplayer, run `./wosnext` with a bundled guest profile or select a trusted relay once with `./wosnext --set-online /path/to/profile`. The next launch connects automatically. [Server setup, chat, public WOS profiles and map selection](MENU.md#play-with-other-people). No relay is bundled with the source code.

For a resumable free-camera tour of your maps, run `./wosnext --photo-queue`. Click or press F9 to save a clean 3840×2160 PNG and load the next map. [Photo queue, review gallery and retakes](PHOTOS.md).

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
