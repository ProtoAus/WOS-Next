# World of Surf Next

## Build (Linux)

You need Git, Rust, GCC, Make, binutils, `glslc`, and the development packages of SDL3, FreeType, libzip, liblzma, zstd and zlib.

```sh
git clone https://github.com/ProtoAus/WOS-Next.git
cd WOS-Next
git clone --no-checkout --depth 1 --branch patch-3040 https://github.com/ProtoAus/ftequakers.git .local/fte-donor
tools/prepare-collision.sh .local/fte-donor
./wosnext --build
```

Put `.bsp` maps in `maps/`, then run `./wosnext`.

## Licence

GPL, version 2 or later: [LICENSE](LICENSE). Parts from other projects and what to include with a download: [NOTICE](NOTICE). Not affiliated with Valve.
