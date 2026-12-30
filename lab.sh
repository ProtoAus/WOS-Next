#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Isolated, no-network compositor for short local validation runs. No host input.
set -eu
cd "$(dirname "$0")"
if [[ -z ${WOS_LOCK_GAME_FD:-} ]]; then exec wos-lock game -- ./lab.sh "$@"; fi
if pgrep -x ftesurf64 >/dev/null; then echo 'Game running; yield.' >&2; exit 75; fi
umask 077
mkdir -p logs
bin=target/release/wosnext
if [[ ${WOSNEXT_BASELINE:-} == 1 ]]; then bin=.local/next-baseline; fi
D=$(mktemp -d "$PWD/logs/lab.XXXXXX")
printf 'lab: %s\n' "$D"
for arg in "$@"; do
    if [[ $arg == --validate ]]; then
        export VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation
        export VK_LOADER_DEBUG=layer,error VK_KHRONOS_VALIDATION_LOG_FILENAME="$D/vvl.txt"
    fi
done
mkdir "$D/run" "$D/config" "$D/nv"
printf '%s\n' '<labwc_config><windowRules><windowRule identifier="*" serverDecoration="no"><action name="Maximize"/></windowRule></windowRules></labwc_config>' > "$D/config/rc.xml"
{
 printf '#!/bin/bash\nset -u\nwlr-randr --output HEADLESS-1 --custom-mode 1920x1200 || exit 1\ncd %q\n' "$PWD"
 printf '%q ' "$PWD/$bin" "$@"
 printf '> %q 2>&1\necho $? > %q\nlabwc -e\n' "$D/program" "$D/result"
} > "$D/launch"
chmod +x "$D/launch"
env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR="$D/run" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=gles2 WLR_HEADLESS_OUTPUTS=1 __GL_SHADER_DISK_CACHE_PATH="$D/nv" XDG_CACHE_HOME="$D/nv" SDL_VIDEO_DRIVER=wayland unshare -cn timeout -k 2 45 labwc -C "$D/config" -s "$D/launch" > "$D/lab" 2>&1 || { tail -25 "$D/lab"; exit 1; }
tail -30 "$D/program"
exit "$(<"$D/result")"
