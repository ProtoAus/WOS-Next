#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Writes the signed note that tells downloaded games about a release.
#   tools/update_note.sh "NUMBER TAG" FOLDER-WITH-THE-DOWNLOADS KEY.pem > latest
# NUMBER and TAG are the WOS_RELEASE the games were built with. NUMBER grows
# with every release. The key never belongs into a repository.
set -euo pipefail
[[ $# = 3 && $1 =~ ^[1-9][0-9]*\ v[A-Za-z0-9.-]+$ && -d $2 && -f $3 ]] || { sed -n 3,7p "$0" >&2; exit 2; }
tag=${1#* }; tmp=$(mktemp -d); trap 'rm -f "$tmp"/{body,sig}; rmdir "$tmp"' EXIT
{
  echo 'wos-next update 1'
  echo "release $1"
  for file in linux-x86_64.tar.gz windows-x64.zip; do
    path=$2/WOS-Next-$tag-$file
    echo "${file%%.*} $(stat -c %s "$path") $(sha256sum < "$path" | cut -d' ' -f1)"
  done
} > "$tmp/body"
openssl pkeyutl -sign -rawin -inkey "$3" -in "$tmp/body" -out "$tmp/sig"
cat "$tmp/body"; echo "signature $(od -An -v -tx1 "$tmp/sig" | tr -d ' \n')"
