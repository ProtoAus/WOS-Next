#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Put every licence text a binary package needs into its folder. Run it with the
# Rust toolchain that built the program: the standard library's notices come from there.
set -euo pipefail
if (($# != 1)) || [[ ! -d $1 ]]; then
    echo "usage: $0 /path/to/package-folder" >&2
    exit 2
fi
out=$(realpath "$1")
cd "$(dirname "$0")/.."
rust=$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html
if [[ ! -s $rust ]]; then
    echo "The Rust standard library's notices are missing: $rust" >&2
    echo "They come with rustc from rustup; some distributions leave them out." >&2
    exit 1
fi
mkdir -p "$out/licenses"
install -m 644 LICENSE NOTICE "$out/"
install -m 644 licenses/libraries.txt licenses/libpng.txt assets/fonts/OFL.txt assets/fonts/FONTS.md "$out/licenses/"
install -m 644 third_party/box3d/LICENSE "$out/licenses/Box3D.txt"
# Preserve the embedded MIT notices verbatim alongside Box3D's own license.
install -m 644 third_party/box3d/src/{qsort,verstable}.h "$out/licenses/"
install -m 644 "$rust" "$out/licenses/Rust.html"
echo "Licence texts are in $out"
