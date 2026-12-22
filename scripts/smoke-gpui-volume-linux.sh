#!/usr/bin/env bash
# Linux-only regression for the preview floating island. No real library or audio device.
set -euo pipefail
if (( $# != 2 )) || [[ ! -x $1 ]]; then
    printf 'Usage: %s /absolute/path/to/meliora NEW_RESULTS_DIRECTORY\n' "${0##*/}" >&2
    exit 2
fi
for exe in Xvfb xdotool xwininfo xauth openssl python3 import convert tesseract; do
    command -v "$exe" >/dev/null || { printf 'Missing tool: %s\n' "$exe" >&2; exit 2; }
done
bin=$(realpath -- "$1")
mkdir -- "$2"  # Never reuse a results directory or an existing profile.
out=$(cd -- "$2" && pwd -P)
mkdir -p "$out"/{home,run,log}
chmod 700 "$out"/{home,run}
export HOME=$out/home XDG_RUNTIME_DIR=$out/run
export XDG_DATA_HOME=$HOME/data XDG_CONFIG_HOME=$HOME/config XDG_CACHE_HOME=$HOME/cache XDG_STATE_HOME=$HOME/state
export LISTENFREE_PREVIEW_LOG_DIR=$out/log
export ALSA_CONFIG_PATH=$out/alsa.conf
printf 'pcm.!default { type null }\n' > "$ALSA_CONFIG_PATH"
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
mkdir -p "$XDG_CACHE_HOME"
display=${LF_X_DISPLAY:-92}
[[ $display =~ ^[1-9][0-9]{0,3}$ ]] || exit 2
export XAUTHORITY=$out/run/xauth
touch "$XAUTHORITY"
chmod 600 "$XAUTHORITY"
transport=(-nolisten tcp)
export DISPLAY=:$display
if [[ ${LF_X_TCP:-0} == 1 ]]; then
    # Use only on an isolated runner that cannot bind Unix sockets. Access still requires a fresh cookie.
    transport=(-listen tcp -nolisten local -nolisten unix)
    export DISPLAY=127.0.0.1:$display
fi
xauth add "$DISPLAY" MIT-MAGIC-COOKIE-1 "$(openssl rand -hex 16)"
Xvfb ":$display" "${transport[@]}" -auth "$XAUTHORITY" -screen 0 1280x800x24 >"$out/xvfb.log" 2>&1 &
xvfb=$!
app=
cleanup() {
    if [[ -n $app ]]; then kill "$app" 2>/dev/null || :; wait "$app" 2>/dev/null || :; fi
    kill "$xvfb" 2>/dev/null || :
    wait "$xvfb" 2>/dev/null || :
}
trap cleanup EXIT
for i in {1..25}; do
    kill -0 "$xvfb"
    if xwininfo -root >/dev/null 2>&1; then break; fi
    sleep .2
done
xwininfo -root >/dev/null
if XAUTHORITY=/dev/null xwininfo -root >/dev/null 2>&1; then
    printf 'Display unexpectedly accepted an unauthenticated request.\n' >&2
    exit 1
fi
"$bin" >"$out/app.log" 2>&1 &
app=$!
win=
for i in {1..50}; do
    kill -0 "$app"
    win=$(xdotool search --onlyvisible --pid "$app" 2>/dev/null | head -1) || :
    if [[ -n $win ]]; then break; fi
    sleep .2
done
[[ -n $win ]] || { printf 'No visible app window.\n' >&2; exit 1; }
xdotool windowmove "$win" 0 0 windowsize "$win" 800 620 windowfocus "$win"
for i in {1..60}; do
    kill -0 "$app"
    if grep -Fq '[startup] tray and media keys wired' "$out/app.log"; then break; fi
    sleep .2
done
grep -Fq '[startup] tray and media keys wired' "$out/app.log"
sleep .5
xwininfo -id "$win" > "$out/window.txt"
grep -q 'Width: 800' "$out/window.txt"
grep -q 'Height: 620' "$out/window.txt"
# GPUI coordinates for the 800x620 test window, at default Xvfb scaling.
read_pct() {
    local state=$1
    convert "$out/$state.png" -crop 26x18+708+433 +repage -filter Lanczos -resize 500% -colorspace Gray -negate "$out/$state-value.png"
    tesseract "$out/$state-value.png" stdout --psm 7 -c tessedit_char_whitelist=0123456789 2>/dev/null | tr -d '[:space:]'
}
before=
for i in {1..6}; do
    xdotool mousemove --window "$win" 600 420
    sleep .20
    xdotool mousemove --window "$win" 721 556
    sleep .45
    import -window "$win" "$out/before.png"
    before=$(read_pct before)
    if [[ $before == 100 ]]; then break; fi
done
printf 'before=%s\n' "$before" | tee "$out/values.txt"
[[ $before == 100 ]] || { printf 'Inconclusive: initial capsule did not render at the test coordinates.\n' >&2; exit 2; }
if [[ ${LF_SMOKE_SCENARIO:-drag} == escape ]]; then
    xdotool key Escape
    sleep .50
    import -window "$win" "$out/escape.png"
    value=$(read_pct escape)
    printf 'after-escape=%s\n' "$value" | tee -a "$out/values.txt"
    [[ -z $value ]]
    # Reopen after moving away. Next test uses a focusable library section.
    xdotool mousemove --window "$win" 600 420
    sleep .25
    xdotool mousemove --window "$win" 721 556
    sleep .45
    import -window "$win" "$out/reopened.png"
    [[ $(read_pct reopened) == 100 ]]
    xdotool mousemove --window "$win" 65 166 click 1
    sleep .4
    xdotool mousemove --window "$win" 721 556
    sleep .45
    import -window "$win" "$out/library-before.png"
    [[ $(read_pct library-before) == 100 ]]
    xdotool key Escape
    sleep .50
    import -window "$win" "$out/library-escape.png"
    value=$(read_pct library-escape)
    printf 'library-after-escape=%s\n' "$value" | tee -a "$out/values.txt"
    [[ -z $value ]]
    # Modal must win: use the application command palette, originally bound to Ctrl+Shift+P.
    xdotool mousemove --window "$win" 600 420
    sleep .25
    xdotool mousemove --window "$win" 721 556
    sleep .45
    import -window "$win" "$out/modal-volume-before.png"
    [[ $(read_pct modal-volume-before) == 100 ]]
    xdotool key ctrl+shift+p
    sleep .50
    import -window "$win" "$out/modal-open.png"
    xdotool key Escape
    sleep .50
    import -window "$win" "$out/modal-after.png"
    exit 0
fi
[[ ${LF_SMOKE_SCENARIO:-drag} == drag ]] || { printf 'Unknown LF_SMOKE_SCENARIO.\n' >&2; exit 2; }
xdotool mousemove --window "$win" 721 465
sleep .10
# Enqueue press and move in the same X11 batch, then keep holding without further motion.
python3 - <<'PY'
from ctypes import CDLL, c_int, c_uint, c_ulong, c_void_p
x = CDLL("libX11.so.6")
t = CDLL("libXtst.so.6")
x.XOpenDisplay.argtypes = [c_void_p]
x.XOpenDisplay.restype = c_void_p
x.XFlush.argtypes = x.XCloseDisplay.argtypes = [c_void_p]
t.XTestFakeButtonEvent.argtypes = [c_void_p, c_uint, c_int, c_ulong]
t.XTestFakeMotionEvent.argtypes = [c_void_p, c_int, c_int, c_int, c_ulong]
display = x.XOpenDisplay(None)
assert display
assert t.XTestFakeButtonEvent(display, 1, 1, 0)
assert t.XTestFakeMotionEvent(display, 0, 677, 505, 0)
x.XFlush(display)
x.XCloseDisplay(display)
PY
sleep .40
import -window "$win" "$out/held.png"
xdotool mouseup 1 mousemove --window "$win" 721 556
sleep .40
import -window "$win" "$out/released.png"
for state in held released; do
    value=$(read_pct "$state")
    printf '%s=%s\n' "$state" "$value" | tee -a "$out/values.txt"
done
held=$(sed -n 's/^held=//p' "$out/values.txt")
released=$(sed -n 's/^released=//p' "$out/values.txt")
[[ $held =~ ^[0-9]+$ && $held == "$released" ]]
(( held >= 30 && held <= 42 ))
