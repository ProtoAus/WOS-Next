# World of Surf Next

A standalone surf game for Linux. Practise a route, race your best time or join friends on a private network. Bring your own trusted `.bsp` maps.

For a resumable free-camera tour of your maps, run `./wosnext --photo-queue`. Click or press F9 to save a clean 3840×2160 PNG and load the next map. [Photo queue, review gallery and retakes](PHOTOS.md).

## Build on Linux

Install Git, Rust with Cargo, Python 3, GCC, Make, binutils and `glslc`, plus the development packages for SDL3, FreeType, libpng 1.6, libzip, liblzma, zstd and zlib.

```sh
git clone https://github.com/ProtoAus/WOS-Next.git
cd WOS-Next
cargo build --release --locked
```

## Play

Put your maps in `maps/`. Replace `surf_anubis` below with an installed map name, without the `.bsp` extension.

| To | Run |
|---|---|
| Browse maps and customise your rider | `./wosnext` |
| Practise offline | `./wosnext surf_anubis` |
| Try two players on one PC | `bash rooms/play.sh duo surf_anubis` |

The browser opens on **Lobbies**. Choose **Maps** to see installed maps or **Rider** (F4) to customise your robot. Joining from the browser requires a connected lobby. For a second computer, [set up a private lobby](MENU.md#different-computers-on-a-trusted-lan).

[Menu and controls](MENU.md) · [Rooms and live sessions](rooms/README.md) · [Record and verify runs](REPLAYS.md) · [Patch notes](CHANGELOG.md)

[GPL v2 or later](LICENSE) · [Third-party notices](NOTICE) · Not affiliated with Valve.
