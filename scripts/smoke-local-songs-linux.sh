#!/usr/bin/env bash
# Actual GPUI interaction regression for the 0006 local song table.
# Requires the 512+3 synthetic fixture, Xvfb, xdotool, PulseAudio, ImageMagick.
# Coordinates intentionally match the tested 1000x660 preview layout.
set -euo pipefail
if [[ $# != 3 || ! -x "$1" || ! -d "$2" ]]; then
  echo "Usage: ${0##*/} LINKED_LINUX_PREVIEW SYNTHETIC_COMBINED_LIBRARY NEW_RESULTS_DIR" >&2; exit 2
fi
for t in Xvfb xauth xdotool pulseaudio import openssl python3; do command -v "$t" >/dev/null || exit 2; done
bin=$(realpath -- "$1"); library=$(realpath -- "$2"); out=$(realpath -m -- "$3")
for name in 01-karaoke.flac 02-lines.flac 03-no-lyrics.flac; do [[ -f "$library/$name" ]] || exit 2; done
[[ $(find "$library" -maxdepth 1 -name '*.flac' | wc -l) == 515 ]] || { echo "Expected the synthetic 512+3 FLAC fixture." >&2; exit 2; }
# Real portable startup, explicit import, old-path sentinel and invalid-marker checks.
LF_X_DISPLAY=${LF_X_DISPLAY:-97} bash "$(dirname "$0")/smoke-portable-preview-linux.sh" "$bin" "$library" "$out"
export HOME=$out/home XDG_RUNTIME_DIR=$out/run
export XDG_DATA_HOME=$HOME/data XDG_CONFIG_HOME=$HOME/config XDG_CACHE_HOME=$HOME/cache XDG_STATE_HOME=$HOME/state
mkdir -p "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
export PULSE_RUNTIME_PATH=$out/run PULSE_SERVER=tcp:127.0.0.1:${LF_PULSE_PORT:-47166}
export ALSA_CONFIG_PATH=$out/pulse-alsa.conf
printf 'pcm.!default { type pulse }\nctl.!default { type pulse }\n' >"$ALSA_CONFIG_PATH"
# LF_ALSA_PLUGIN_DIR/ALSA_PLUGIN_DIR may point at the rootless sysroot plugins.
display=${LF_SONGS_DISPLAY:-98}
[[ $display =~ ^[1-9][0-9]{0,3}$ ]] || exit 2
transport=(-nolisten tcp); export DISPLAY=":$display"
if [[ ${LF_X_TCP:-0} == 1 ]]; then
  transport=(-listen tcp -nolisten local -nolisten unix); export DISPLAY="127.0.0.1:$display"
fi
export XAUTHORITY=$out/run/song-xauth
touch "$XAUTHORITY"; chmod 600 "$XAUTHORITY"
xauth add "$DISPLAY" MIT-MAGIC-COOKIE-1 "$(openssl rand -hex 16)"
Xvfb ":$display" "${transport[@]}" -auth "$XAUTHORITY" -screen 0 1300x850x24 >"$out/song-xvfb.log" 2>&1 &
xvfb=$! pulse= app=
cleanup(){ for pid in "$app" "$pulse" "$xvfb"; do if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || :; wait "$pid" 2>/dev/null || :; fi; done; }
trap cleanup EXIT
pulseaudio -n --exit-idle-time=-1 --log-target=stderr -L "module-null-sink sink_name=lf" -L "module-native-protocol-tcp auth-ip-acl=127.0.0.1 port=${LF_PULSE_PORT:-47166}" >"$out/song-pulse.log" 2>&1 &
pulse=$!
sleep .8
start_app(){
  "$out/bundle/meliora" >"$out/$1.log" 2>&1 & app=$!
  win=
  for i in {1..100}; do
    kill -0 "$app"
    win=$(xdotool search --onlyvisible --pid "$app" 2>/dev/null | head -1) || :
    if [[ -n $win ]] && grep -Fq '[startup] tray and media keys wired' "$out/$1.log"; then break; fi
    sleep .2
  done
  [[ -n $win ]] && grep -Fq '[startup] tray and media keys wired' "$out/$1.log"
  xdotool windowmove "$win" 0 0 windowsize "$win" 1000 660 windowfocus "$win"
  sleep .5
  xdotool mousemove --window "$win" 65 166 click 1
  sleep .6
  grep -q 'table rows loaded table=Tracks rows=515' "$out/$1.log"
}
stop_app(){
  xdotool windowfocus "$win" key ctrl+q
  for i in {1..40}; do if ! kill -0 "$app" 2>/dev/null; then break; fi; sleep .2; done
  if kill -0 "$app" 2>/dev/null; then echo "app did not quit" >&2; exit 1; fi
  wait "$app"
  app=
}
shot(){ import -window "$win" "$out/$1.png"; }
click(){ xdotool mousemove --window "$win" "$1" "$2" click 1; }
start_app song-live
click 380 160; sleep .4; shot selected
! grep -q 'Opening track' "$out/song-live.log"
xdotool key Return; sleep .8; shot enter-play
grep -Fq "Opening track '$library/03-no-lyrics.flac'" "$out/song-live.log"
grep -Fq 'first samples submitted' "$out/song-live.log"
click 530 594; sleep .35
click 380 160; xdotool key End; sleep .6; shot end-selection
xdotool key Home; sleep .5; shot home-selection
[[ $(grep -c 'Opening track' "$out/song-live.log") == 1 ]]
xdotool mousemove --window "$win" 400 300 click --repeat 60 --delay 10 5
sleep .7; shot scroll
click 974 70; sleep .5; shot wide
click 400 300; xdotool key Home; sleep .5; shot wide-home
click 654 168; sleep .6; shot liked
# Length goes before Album; persisted width must change in actual UI.
xdotool mousemove --window "$win" 941 118 mousedown 1; sleep .15
xdotool mousemove --window "$win" 923 118; sleep .2
xdotool mousemove --window "$win" 740 118; sleep .25; xdotool mouseup 1
sleep .65; shot reordered
xdotool mousemove --window "$win" 778 118 mousedown 1; sleep .15
xdotool mousemove --window "$win" 820 118; sleep .15
xdotool mousemove --window "$win" 875 118; sleep .25; xdotool mouseup 1
sleep .65; shot resized
click 380 118; sleep .6; shot sorted-ascending
xdotool click 1; sleep .6; shot sorted-descending
xdotool key Return; sleep .65; shot sorted-enter
[[ $(grep -Fc "Opening track '$library/03-no-lyrics.flac'" "$out/song-live.log") == 2 ]]
click 530 594; sleep .3
xdotool mousemove --window "$win" 420 227 click --repeat 2 --delay 80 1
sleep .65; shot double-play
grep -Fq "Opening track '$library/01-karaoke.flac'" "$out/song-live.log"
click 530 594; sleep .3
xdotool mousemove --window "$win" 273 168; sleep .4; shot hover-play
xdotool click 1; sleep .65; shot hover-played
grep -Fq "Opening track '$library/02-lines.flac'" "$out/song-live.log"
click 530 594; sleep .3
xdotool mousemove --window "$win" 632 229; sleep .3; xdotool click 1
sleep .3; shot play-next
grep -Fq "Inserting file to queue at position 1: $library/01-karaoke.flac" "$out/song-live.log"
click 870 594; sleep .7; shot compact-queue
xdotool mousemove --window "$win" 400 230 click 3; sleep .45; shot context-menu
# Clicking outside dismisses the context menu without triggering a global Escape action.
click 250 96; sleep .3
stop_app
! grep -q 'PANIC captured\|panicked at' "$out/song-live.log"
profile="$out/bundle/ListenFreeNextPreview-data"
python3 - "$profile/data/app_data.json" <<'PY'
import json,sys
d=json.load(open(sys.argv[1])); t=d["table_settings"]["tracks"]
assert t["column_order"] == ["title","length","album"], t
assert t["column_widths"]["length"] >= 160.0, t
assert t["sort"]["column"]=="title" and not t["sort"]["ascending"], t
print("PERSISTED_TABLE",json.dumps(t,ensure_ascii=False))
PY
start_app song-restart
shot restarted-compact
click 974 70; sleep .65; shot restarted-wide
stop_app
! grep -q 'PANIC captured\|panicked at' "$out/song-restart.log"
printf '%s\n' 'GUI regression assertions passed. Screenshots require visual review; this is not Windows runtime or a performance test.' | tee "$out/song-results.txt"
