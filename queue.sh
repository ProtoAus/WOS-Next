#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Queue a single short local diagnostic behind the other World of Surf jobs.
set -eu
cd "$(dirname "$0")"
exec {fd}>>"$HOME/.local/state/worldofsurf/locks/game.lock"
flock -x -w 480 "$fd" || exit 75
if pgrep -x ftesurf64 >/dev/null; then echo 'Game running; yield.' >&2; exit 75; fi
export WOS_LOCK_GAME_FD=$fd
exec wos-lock game -- "$@"
