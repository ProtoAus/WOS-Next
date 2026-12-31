#!/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
# Exercise the real console over a private Wayland socket. No desktop input.
# WOS_VIDEO_DRIVER=x11: through Xwayland, as SDL chooses on many desktops.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${WOS_LOCK_GAME_FD:-} ]]; then exec ./queue.sh bash tests/switch.sh; fi
if pgrep -x 'ftesurf64|fteqw64' >/dev/null; then exit 75; fi
umask 077
pairs=${WOS_SWITCH_PAIRS:-1}
if [[ ! $pairs =~ ^([1-9]|[1-4][0-9]|50)$ ]]; then
    echo 'WOS_SWITCH_PAIRS must be 1..50' >&2
    exit 2
fi
if (( pairs > 1 )) && [[ ${WOS_REUSE_CHECK:-0} != 1 ]]; then
    echo 'WOS_SWITCH_PAIRS requires WOS_REUSE_CHECK=1' >&2
    exit 2
fi
# Half a minute of a run first.
if [[ ${WOS_CRASH_CHECK:-0} == 1 || ${WOS_REWIND_CHECK:-0} == 1 ]]; then pairs=2; fi
mkdir -p logs
D=$(mktemp -d "$PWD/logs/switch.XXXXXX")
echo "Map switch evidence: $D"
mkdir "$D/run" "$D/config" "$D/nv"
printf '%s\n' '<labwc_config><windowRules><windowRule identifier="*" serverDecoration="no"><action name="Maximize"/></windowRule></windowRules></labwc_config>' >"$D/config/rc.xml"
printf '#!/bin/bash\ncd %q\npython3 -B tests/switch.py >%q 2>&1 && touch %q\nlabwc -e\n' "$PWD" "$D/check" "$D/passed" >"$D/probe"
chmod 700 "$D/probe"
if [[ ${WOS_FULLSCREEN_CHECK:-0} == 1 ]]; then
    printf '%s\n' '<labwc_config><windowRules><windowRule identifier="*" serverDecoration="no"/></windowRules></labwc_config>' >"$D/config/rc.xml"
fi
if [[ ${WOS_VALIDATE:-0} == 1 ]]; then
    export VK_LOADER_DEBUG=layer,error VK_KHRONOS_VALIDATION_LOG_FILENAME="$D/vvl.txt"
fi
# Xwayland wants a folder for its sockets that belongs to root or to it. In here
# the usual one belongs to nobody, so it gets one that only this test can see.
sockets=
if [[ ${WOS_VIDEO_DRIVER:-} == x11 ]]; then
    sockets='mkdir -p /tmp/.X11-unix && mount -t tmpfs tmpfs /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix && '
fi
env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS \
    XDG_RUNTIME_DIR="$D/run" WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=gles2 WLR_HEADLESS_OUTPUTS=1 \
    __GL_SHADER_DISK_CACHE_PATH="$D/nv" XDG_CACHE_HOME="$D/nv" SDL_VIDEO_DRIVER="${WOS_VIDEO_DRIVER:-wayland}" \
    unshare -cnm --keep-caps bash -c "$sockets"'exec "$@"' - \
    timeout -k 2 "$((25+20*pairs))" labwc -C "$D/config" -s "$D/probe" >"$D/lab" 2>&1
if [[ ! -f $D/passed ]]; then tail -12 "$D/check"; exit 1; fi
tail -5 "$D/check"
if [[ ${WOS_VALIDATE:-0} == 1 ]]; then
    grep -q 'Insert instance layer.*VK_LAYER_KHRONOS_validation' "$D/program"
    if [[ -s $D/vvl.txt ]] || grep -E 'Validation Error|VUID-|ERROR / SPEC|SYNC-HAZARD' "$D/program"; then exit 1; fi
fi
