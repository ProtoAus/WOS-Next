#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Offline display sweep. Give other users the game lock after each small batch.
set -euo pipefail
cd "$(dirname "$0")"
umask 077
case ${1:-} in ''|--refresh) ;; *) echo 'usage: ./gallery.sh [--refresh]' >&2; exit 2;; esac
mkdir -p shots/gallery logs/gallery
run=$(mktemp -d logs/gallery/run.XXXXXX)
echo "Reports: $run"
./wosnext --maps >"$run/catalog"
sha256sum target/release/wosnext >"$run/build.sha256"
: >"$run/rendered.jsonl"
while IFS= read -r group; do
    first=${group%%,*}
    echo "Testing from $first"
    sha256sum --check --status "$run/build.sha256"
    ./queue.sh ./lab.sh --gallery "$group" --validate >"$run/$first.log" 2>&1 || {
        status=$?; echo "Batch $first failed ($status)"; exit "$status";
    }
    lab=$(awk '/^lab: /{print $2;exit}' "$run/$first.log")
    [[ -s $lab/program && -f $lab/vvl.txt && ! -s $lab/vvl.txt ]]
    grep -q 'VK_LAYER_KHRONOS_validation' "$lab/program"
    grep '^{"map":' "$lab/program" >>"$run/rendered.jsonl"
done < <(while IFS= read -r name; do
    [[ ${1:-} != --refresh && -s shots/gallery/$name.png ]] || echo "$name"
done <"$run/catalog" | xargs -r -n8 | tr ' ' ',')
sha256sum --check --status "$run/build.sha256"
if [[ ${1:-} == --refresh ]]; then
    python3 -B .local/mapqa/check.py "$run/rendered.jsonl" >"$run/report.txt"
    cp "$run/rendered.jsonl" logs/maps-final.jsonl
    cp "$run/report.txt" logs/check-final.txt
    python3 -B .local/mapqa/shots.py --size 1920 1200 shots/gallery/*.png >logs/screening.txt
    python3 -B gallery.py
fi
echo 'Sweep finished.'
