#!/usr/bin/env bash
set -euo pipefail
# Tests the linked Linux --features online_sources application, not a simulator.
if [[ $# != 3 || ! -x "$1" || ! -d "$2" ]]; then
  echo "Usage: ${0##*/} LINKED_LINUX_HTTP_PREVIEW SYNTHETIC_FIXTURE_DIR NEW_RESULTS_DIR" >&2
  exit 2
fi
for t in Xvfb xauth xdotool pulseaudio openssl python3; do command -v "$t" >/dev/null || exit 2; done
bin=$(realpath -- "$1"); library=$(realpath -- "$2"); D=$(realpath -m -- "$3")
script_dir=$(cd "$(dirname "$0")" && pwd -P)
[[ ! -e "$D" && ! -L "$D" ]] || exit 2
for name in 01-karaoke.flac 03-no-lyrics.flac; do [[ -f "$library/$name" ]] || exit 2; done
display=${LF_HTTP_DISPLAY:-107}
pulse_port=${LF_HTTP_PULSE_PORT:-47172}
http_port=${LF_HTTP_PORT:-47210}
[[ $display =~ ^[1-9][0-9]{0,3}$ && $pulse_port =~ ^[0-9]{4,5}$ && $http_port =~ ^[0-9]{4,5}$ ]] || exit 2
mkdir -p "$D"/{home/data/listenfreenextpreview,home/config,home/cache,home/state,run,logs}
chmod 700 "$D/run" "$D/home"
export HOME=$D/home XDG_RUNTIME_DIR=$D/run XDG_DATA_HOME=$D/home/data XDG_CONFIG_HOME=$D/home/config XDG_CACHE_HOME=$D/home/cache XDG_STATE_HOME=$D/home/state LISTENFREE_PREVIEW_LOG_DIR=$D/logs
printf '{"scanning":{"paths":[],"watch_for_changes":false},"update":{"auto_check":false,"auto_download":false},"playback":{"audio_cache_enabled":false}}\n' > "$XDG_DATA_HOME/listenfreenextpreview/settings.json"
export PULSE_RUNTIME_PATH=$D/run PULSE_SERVER=tcp:127.0.0.1:$pulse_port
export ALSA_CONFIG_PATH=$D/pulse-alsa.conf
printf 'pcm.!default { type pulse }\nctl.!default { type pulse }\n' >"$ALSA_CONFIG_PATH"
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
transport=(-nolisten tcp); export DISPLAY=":$display"
if [[ ${LF_X_TCP:-0} == 1 ]]; then
  transport=(-listen tcp -nolisten local -nolisten unix); export DISPLAY="127.0.0.1:$display"
fi
export XAUTHORITY=$D/run/xauth
touch "$XAUTHORITY"; chmod 600 "$XAUTHORITY"
xauth add "$DISPLAY" MIT-MAGIC-COOKIE-1 "$(openssl rand -hex 16)"
Xvfb ":$display" "${transport[@]}" -auth "$XAUTHORITY" -screen 0 1300x850x24 >"$D/xvfb.log" 2>&1 &
xvfb=$! pulse= app= server=
cleanup(){ for pid in "$app" "$pulse" "$server" "$xvfb"; do if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || :; wait "$pid" 2>/dev/null || :; fi; done; }
trap cleanup EXIT
pulseaudio -n --exit-idle-time=-1 --log-target=stderr -L "module-null-sink sink_name=lf" -L "module-native-protocol-tcp auth-ip-acl=127.0.0.1 port=$pulse_port" >"$D/pulse.log" 2>&1 &
pulse=$!
python3 "$script_dir/serve-synthetic-range.py" "$library/03-no-lyrics.flac" "$http_port" >"$D/server.log" 2>&1 &
server=$!
sleep .8
kill -0 "$xvfb" "$pulse" "$server"
# The synthetic query value is a log-redaction sentinel, not a real token.
"$bin" "http://127.0.0.1:$http_port/track.flac?synthetic_token=not-a-real-secret" "$library/01-karaoke.flac" >"$D/app.log" 2>&1 &
app=$!
for i in {1..100}; do
 kill -0 "$app"
 win=$(xdotool search --onlyvisible --pid "$app" 2>/dev/null | head -1) || :
 if [[ -n $win ]] && grep -Fq '[startup] tray and media keys wired' "$D/app.log"; then break; fi
 sleep .2
done
[[ -n $win ]] || exit 1
grep -Fq '[startup] tray and media keys wired' "$D/app.log"
xdotool windowmove "$win" 0 0 windowsize "$win" 1100 710 windowfocus "$win"
sleep 4
grep -Fq "opened remote media stream" "$D/app.log"
grep -Fq "first samples submitted" "$D/app.log"
grep -Fq "range_start=0" "$D/server.log"
! grep -q 'not-a-real-secret' "$D/app.log"
for i in {1..100}; do
  kill -0 "$app"
  if grep -Fq "Opening next file in queue at index 1" "$D/app.log"; then break; fi
  sleep .25
done
grep -Fq "Opening track '$library/01-karaoke.flac'" "$D/app.log"
grep -Fq "Opening next file in queue at index 1" "$D/app.log"
grep -Fq "attaching pre-opened media stream" "$D/app.log"
python3 - "$D/app.log" <<'CHECK'
from pathlib import Path
import sys
text=Path(sys.argv[1]).read_text()
markers=["opened remote media stream", "first samples submitted",
         "EOF, moving to next song", "Opening next file in queue at index 1",
         "attaching pre-opened media stream"]
offset=-1
for marker in markers:
    offset=text.find(marker,offset+1)
    if offset < 0:
        raise SystemExit("Missing ordered log marker: " + marker)
CHECK
xdotool windowfocus "$win" key ctrl+q
for i in {1..40}; do if ! kill -0 "$app" 2>/dev/null; then break; fi; sleep .2; done
if kill -0 "$app" 2>/dev/null; then echo "app did not quit" >&2; exit 1; fi
wait "$app"; app=
grep -Ei 'remote media stream|first samples submitted|pre-opened|gapless|Opening track|Queueing media' "$D/app.log" | tail -20
! grep -q 'not-a-real-secret\|PANIC captured' "$D/app.log"
