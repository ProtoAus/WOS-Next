# World of Surf Next

## Build on Linux

**1. Install what it needs.** Open a terminal and paste the lines for your system.

Arch, CachyOS, EndeavourOS:

```sh
sudo pacman -Syu --needed base-devel git rust python shaderc sdl3 freetype2 libpng libzip curl json-c libjpeg-turbo
```

Ubuntu 26.04 or newer:

```sh
sudo apt update
sudo apt install git rustup python3 build-essential pkg-config glslc libsdl3-dev libfreetype-dev libpng-dev libzip-dev liblzma-dev libzstd-dev libcurl4-openssl-dev libjson-c-dev libjpeg-dev
rustup default stable
```

**2. Download and play.**

```sh
git clone https://github.com/ProtoAus/WOS-Next.git
cd WOS-Next
./wosnext
```

The first start builds the game and takes a few minutes. After that it opens right away.

**Play again:** open a terminal in the `WOS-Next` folder and run `./wosnext`.

**Update:** run `git pull`, then `./wosnext --build`.

## Windows

No building needed. This is an early test version.

1. Open [Releases](https://github.com/ProtoAus/WOS-Next/releases) and download the newest file that ends in `windows-x64.zip`.
2. Right-click the file and choose **Extract All**.
3. Open the `WOS-Next` folder inside and start `WOS-Next.exe`.

---

[GPL v2 or later](LICENSE) · [Third-party notices](NOTICE) · Not affiliated with Valve.
