#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Offline export from a local Git object database. Do not switch or modify
# the donor checkout; never populate the build's include path with its tree.
set -euo pipefail
commit=6530f74b67fe5587725ff1106e9e60bc7ae30f37
if (($# != 1)); then
    echo "usage: $0 /path/to/ftequakers (containing $commit)" >&2
    exit 2
fi
repo=$(realpath "$1")
cd "$(dirname "$0")/.."
manifest=$PWD/motion/collision.sha256
dest=$PWD/.local/fte-collision
if [[ -e $dest || -L $dest ]]; then
    echo "$dest already exists; checking without replacing it."
    exec make -s -C motion verify
fi
export GIT_NO_LAZY_FETCH=1 GIT_NO_REPLACE_OBJECTS=1
git -C "$repo" cat-file -e "$commit^{commit}"
mkdir -p .local
stage=$(mktemp -d "$PWD/.local/collision.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
while read -r digest file; do
    [[ $digest =~ ^[0-9a-f]{64}$ && $file != /* && $file != *..* ]]
    mkdir -p "$stage/$(dirname "$file")"
    git -C "$repo" cat-file blob "$commit:$file" >"$stage/$file"
done <"$manifest"
make -s -C motion FTE="$stage" verify
mv -T --no-clobber "$stage" "$dest"
[[ ! -d $stage ]]
echo "Verified and installed the collision subset at $dest"
