#!/usr/bin/env bash
# Linux Xvfb integration test for portable profile isolation; synthetic library only.
set -euo pipefail
if [[ $# -ne 3 || ! -x "$1" || ! -d "$2" ]]; then
  echo "Usage: ${0##*/} LINKED_LINUX_PREVIEW SYNTHETIC_LIBRARY NEW_RESULTS_DIR" >&2; exit 2
fi
for tool in Xvfb xdotool xauth openssl xwininfo python3 import; do command -v "$tool" >/dev/null || exit 2; done
bin=$(realpath -- "$1"); library=$(cd -- "$2" && pwd -P)
mkdir -- "$3"; out=$(cd -- "$3" && pwd -P)
mkdir -p "$out"/{bundle,home,run,outside-log}
cp --reflink=auto -- "$bin" "$out/bundle/meliora"
printf 'ListenFree Next Preview portable v1\n' > "$out/bundle/ListenFreeNext.portable"
export HOME=$out/home XDG_RUNTIME_DIR=$out/run
export XDG_DATA_HOME=$HOME/data XDG_CONFIG_HOME=$HOME/config XDG_CACHE_HOME=$HOME/cache XDG_STATE_HOME=$HOME/state
export LISTENFREE_PREVIEW_LOG_DIR=$out/outside-log ALSA_CONFIG_PATH=$out/alsa.conf
printf 'pcm.!default { type null }\n' > "$ALSA_CONFIG_PATH"
chmod 700 "$HOME" "$XDG_RUNTIME_DIR"
mkdir -p "$XDG_DATA_HOME"/{listenfreenextpreview,meliora,hummingbird} "$HOME/Music" "$XDG_STATE_HOME"
# Fake ordinary profile intentionally points at an empty synthetic dir; if the
# portable app uses it, the expected portable DB will be missing and snapshot fails.
printf '{"scanning":{"paths":[],"watch_for_changes":false},"update":{"auto_check":false,"auto_download":false}}\n' > "$XDG_DATA_HOME/listenfreenextpreview/settings.json"
printf 'KEEP\n' > "$XDG_DATA_HOME/meliora/sentinel"
printf 'KEEP\n' > "$XDG_DATA_HOME/hummingbird/sentinel"
printf 'KEEP\n' > "$HOME/Music/sentinel"
printf 'KEEP\n' > "$LISTENFREE_PREVIEW_LOG_DIR/sentinel"
snapshot() {
  python3 - "$out" "$1" <<'PY'
import hashlib,json,sys
from pathlib import Path
o=Path(sys.argv[1])
roots=[o/"home/data",o/"home/Music",o/"outside-log"]
r={}
for root in roots:
    for p in sorted(root.rglob("*")):
        name=p.relative_to(o).as_posix()
        r[name]="dir" if p.is_dir() else hashlib.sha256(p.read_bytes()).hexdigest()
(o/sys.argv[2]).write_text(json.dumps(r,sort_keys=True,indent=2)+"\n")
PY
}
snapshot sentinel-before.json
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
display=${LF_X_DISPLAY:-94}
[[ $display =~ ^[1-9][0-9]{0,3}$ ]] || exit 2
export XAUTHORITY=$out/run/xauth
touch "$XAUTHORITY"; chmod 600 "$XAUTHORITY"
transport=(-nolisten tcp); export DISPLAY=":$display"
if [[ ${LF_X_TCP:-0} == 1 ]]; then
  transport=(-listen tcp -nolisten local -nolisten unix)
  export DISPLAY="127.0.0.1:$display"
fi
xauth add "$DISPLAY" MIT-MAGIC-COOKIE-1 "$(openssl rand -hex 16)"
Xvfb ":$display" "${transport[@]}" -auth "$XAUTHORITY" -screen 0 1200x800x24 >"$out/xvfb.log" 2>&1 &
xvfb=$! app= win=
cleanup(){ if [[ -n $app ]]; then kill "$app" 2>/dev/null || :; wait "$app" 2>/dev/null || :; fi; kill "$xvfb" 2>/dev/null || :; wait "$xvfb" 2>/dev/null || :; }
trap cleanup EXIT
for i in {1..30}; do kill -0 "$xvfb"; if xwininfo -root >/dev/null 2>&1; then break; fi; sleep .2; done
xwininfo -root >/dev/null
if XAUTHORITY=/dev/null xwininfo -root >/dev/null 2>&1; then echo 'Display accepted an unauthenticated client.' >&2; exit 1; fi
start_app(){
  local name=$1
  "$out/bundle/meliora" > "$out/$name.log" 2>&1 & app=$!
  win=
  for i in {1..80}; do
    kill -0 "$app"
    win=$(xdotool search --onlyvisible --pid "$app" 2>/dev/null | head -1) || :
    if [[ -n $win ]] && grep -Fq '[startup] tray and media keys wired' "$out/$name.log"; then break; fi
    sleep .2
  done
  [[ -n $win ]] && grep -Fq '[startup] tray and media keys wired' "$out/$name.log"
  xdotool windowmove "$win" 0 0 windowsize "$win" 1000 660 windowfocus "$win"
}
stop_app(){
  xdotool windowfocus "$win" key ctrl+q
  for i in {1..40}; do if ! kill -0 "$app" 2>/dev/null; then break; fi; sleep .2; done
  if kill -0 "$app" 2>/dev/null; then echo 'Application did not quit cleanly.' >&2; exit 1; fi
  wait "$app"; app=
}
profile="$out/bundle/ListenFreeNextPreview-data"
count_tracks(){
  python3 - "$profile/data/library.db" <<'PY'
import sqlite3,sys
from pathlib import Path
with sqlite3.connect(Path(sys.argv[1]).as_uri()+"?mode=ro",uri=True,timeout=1) as conn:
    print(conn.execute("SELECT count(*) FROM track").fetchone()[0])
PY
}
start_app cold
# Wait past startup's scheduled scan; the new portable profile should be empty.
sleep 2
test -f "$profile/data/library.db"
test -f "$profile/logs/meliora.log"
test "$(count_tracks)" = 0
import -window "$win" "$out/cold-empty.png"
stop_app
snapshot sentinel-after-cold.json
cmp "$out/sentinel-before.json" "$out/sentinel-after-cold.json"
# The only imported directory is an explicitly supplied synthetic fixture.
python3 - "$profile/data/settings.json" "$library" <<'PY'
import json,sys
from pathlib import Path
p=Path(sys.argv[1])
settings=json.loads(p.read_text()) if p.is_file() else {}
settings["scanning"]={"paths":[sys.argv[2]],"watch_for_changes":False}
settings["update"]={"auto_check":False,"auto_download":False}
p.write_text(json.dumps(settings,ensure_ascii=False)+"\n",encoding="utf-8")
PY
start_app imported
for i in {1..60}; do
  if grep -q 'Scan complete' "$out/imported.log"; then break; fi
  sleep .2
done
grep -q 'Scan complete' "$out/imported.log"
expected=$(find "$library" -maxdepth 1 -type f -name '*.flac' | wc -l | tr -d ' ')
[[ "$expected" != 0 && "$(count_tracks)" = "$expected" ]]
xdotool mousemove --window "$win" 65 166 click 1
sleep .5; import -window "$win" "$out/imported-tracks.png"
stop_app
snapshot sentinel-after-import.json
cmp "$out/sentinel-before.json" "$out/sentinel-after-import.json"
# This invalid launch does not fall back to the normal profile.
printf 'invalid marker\n' > "$out/bundle/ListenFreeNext.portable"
if "$out/bundle/meliora" > "$out/invalid-marker.log" 2>&1; then
    echo 'Invalid marker unexpectedly started the application.' >&2; exit 1
fi
grep -q 'invalid or redirected preview marker\|unexpected preview marker contents' "$out/invalid-marker.log"
snapshot sentinel-after-invalid.json
cmp "$out/sentinel-before.json" "$out/sentinel-after-invalid.json"
# Restore the fixture marker only, not any user data.
printf 'ListenFree Next Preview portable v1\n' > "$out/bundle/ListenFreeNext.portable"
printf 'cold_tracks=0\nimported_tracks=%s\nordinary_profile_and_external_log_sentinels=unchanged\ninvalid_marker=refused\n' "$expected" | tee "$out/results.txt"
