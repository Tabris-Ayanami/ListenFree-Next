#!/usr/bin/env bash
# Real developer-feature application + pinned SourceHost + fixture HTTP resolver.
# A paced ALSA file/null FIFO captures actual PCM without pretending to be a
# hardware endpoint. Only synthetic fixtures from smoke-now-playing.py.
set -euo pipefail
if [[ $# != 4 || ! -x "$1" || ! -x "$2" || ! -d "$3" ]]; then
  echo "Usage: $0 DEV_SOURCE_SMOKE_APP PINNED_SOURCEHOST SYNTHETIC_FIXTURE_LIBRARY NEW_RESULTS_DIR" >&2; exit 2
fi
for t in Xvfb xauth xdotool import python3 openssl; do command -v "$t" >/dev/null || exit 2; done
bin=$(realpath -- "$1"); host=$(realpath -- "$2"); library=$(realpath -- "$3"); D=$(realpath -m -- "$4")
script_dir=$(cd "$(dirname "$0")" && pwd -P)
[[ ! -e "$D" && ! -L "$D" && "$D" != *\"* && "$D" != *$'\n'* ]] || exit 2
python3 - "$library" <<'PY'
from pathlib import Path
import json,hashlib,sys
d=Path(sys.argv[1]); m=json.loads((d.parent/"verification.json").read_text())
for n in ["01-karaoke.flac","03-no-lyrics.flac"]:
    record=next(x for x in m["tracks"] if x["file"]==n)
    assert hashlib.sha256((d/n).read_bytes()).hexdigest()==record["flac_sha256"]
PY
display=${LF_X_DISPLAY:-117}
port=${LF_FIXTURE_PORT:-47313}
[[ $display =~ ^[1-9][0-9]{0,3}$ && $port =~ ^[0-9]{4,5}$ ]] || exit 2
mkdir -p "$D"/{home/data/listenfreenextpreview,home/config,home/cache,home/state,run,logs}
chmod 700 "$D/run" "$D/home"
export HOME=$D/home XDG_RUNTIME_DIR=$D/run XDG_DATA_HOME=$D/home/data XDG_CONFIG_HOME=$D/home/config XDG_CACHE_HOME=$D/home/cache XDG_STATE_HOME=$D/home/state LISTENFREE_PREVIEW_LOG_DIR=$D/logs
printf '{"scanning":{"paths":[],"watch_for_changes":false},"update":{"auto_check":false,"auto_download":false},"playback":{"audio_cache_enabled":true},"interface":{"language":"en","startup_library_view":"tracks"}}\n' > "$XDG_DATA_HOME/listenfreenextpreview/settings.json"
export ALSA_CONFIG_PATH=$D/asound.conf
mkfifo "$D/capture.fifo"
printf 'pcm.!default { type file slave.pcm "null" file "%s" format "raw" }\npcm.null { type null }\nctl.!default { type hw card 0 }\n' "$D/capture.fifo" >"$ALSA_CONFIG_PATH"
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS PULSE_SERVER
export LIBGL_ALWAYS_SOFTWARE=1
transport=(-nolisten tcp); export DISPLAY=":$display"
if [[ ${LF_X_TCP:-0} == 1 ]]; then
  transport=(-listen tcp -nolisten local -nolisten unix); export DISPLAY="127.0.0.1:$display"
fi
export XAUTHORITY=$D/run/xauth
touch "$XAUTHORITY"; chmod 600 "$XAUTHORITY"
xauth add "$DISPLAY" MIT-MAGIC-COOKIE-1 "$(openssl rand -hex 16)"
Xvfb ":$display" "${transport[@]}" -auth "$XAUTHORITY" -screen 0 1300x850x24 -fp built-ins >"$D/xvfb.log" 2>&1 &
xvfb=$! app= server= capture=
cleanup(){ for pid in "$app" "$server" "$capture" "$xvfb"; do if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || :; wait "$pid" 2>/dev/null || :; fi; done; }
trap cleanup EXIT
python3 "$script_dir/serve-synthetic-lx-source.py" "$library/03-no-lyrics.flac" "$port" >"$D/server.log" 2>&1 &
server=$!
python3 "$script_dir/capture-paced-pcm.py" "$D/capture.fifo" "$D/captured.pcm" >"$D/capture.log" 2>&1 &
capture=$!
sleep .6
kill -0 "$xvfb" "$server" "$capture"
"$bin" --listenfree-source-fixture "$host" "http://127.0.0.1:$port/" "$library/01-karaoke.flac" >"$D/app.log" 2>&1 &
app=$!
for i in {1..100}; do
 kill -0 "$app"
 win=$(xdotool search --onlyvisible --pid "$app" 2>/dev/null | head -1) || :
 if [[ -n $win ]] && grep -Fq '[startup] tray and media keys wired' "$D/app.log"; then break; fi
 sleep .2
done
[[ -n $win ]]
xdotool windowmove "$win" 0 0 windowsize "$win" 1200 740 windowfocus "$win"
for i in {1..30}; do
 kill -0 "$app"
 if grep -Fq "table rows loaded table=Tracks" "$D/app.log" && grep -Fq "first samples submitted" "$D/app.log"; then break; fi
 sleep .2
done
sleep .8
import -window "$win" "$D/online.png"
[[ $(stat -c %s "$D/online.png") -gt 5000 ]] || { echo "Online screenshot was blank" >&2; exit 1; }
for i in {1..100}; do
 kill -0 "$app"
 if grep -Fq "Opening next file in queue at index 1" "$D/app.log"; then break; fi
 sleep .4
done
grep -Fq "Opening next file in queue at index 1" "$D/app.log"
sleep 1
import -window "$win" "$D/local-next.png"
xdotool windowfocus "$win" key ctrl+q
for i in {1..40}; do if ! kill -0 "$app" 2>/dev/null; then break; fi; sleep .2; done
if kill -0 "$app" 2>/dev/null; then echo 'App did not quit' >&2; exit 1; fi
wait "$app"; app=
wait "$capture"; capture=
# File/null has no hardware clock; paced FIFO makes actual PCM drain at
# approximately 48k stereo float32. No real sound-card timing conclusions.
python3 - "$D" <<'PY'
import array, hashlib, json, math, sys
from pathlib import Path
d=Path(sys.argv[1]); server=(d/"server.log").read_text(); app=(d/"app.log").read_text()
def ordered(text,markers):
    pos=-1
    for marker in markers:
        pos=text.find(marker,pos+1)
        assert pos>=0,marker
ordered(server,["resolver expired.flac","expired_403","resolver fresh.flac","fresh_range=0"])
ordered(app,["persisted stream URL expired; retrying with refreshed URL","opened remote media stream","first samples submitted","next track pre-opened","EOF, moving to next song","Opening next file in queue at index 1","attaching pre-opened media stream"])
assert "Float32, rate: 48000, channel_count: 2" in app
assert "PANIC captured" not in app
# The restricted identity must not use the legacy full-track cache, even
# when the user's general cache toggle is enabled.
cache=d/"home/data/listenfreenextpreview/audio_cache"
assert not cache.exists() or not any(p.is_file() for p in cache.rglob("*")), "restricted stream populated shared cache"

s=json.loads((d/"home/data/listenfreenextpreview/playback_session.json").read_text())
assert len(s["queue"])==2
assert s["queue"][0]["online_identity"]["ListenFreeSource"]=={"script_id":"listenfree-fixed-fixture-v1","source":"kw","track_id":"synthetic-track-1","quality":"flac"}
assert s["queue"][0]["persisted_ui"]["name"]=="ListenFree synthetic online track"
assert s["queue"][1]["online_identity"] is None
p=d/"captured.pcm"; data=p.read_bytes()
assert 384000*8 <= len(data) <= 384000*60+3072
a=array.array("f");a.frombytes(data[:len(data)//4*4])
nonzero=sum(math.isfinite(v) and abs(v)>1e-8 for v in a)
assert nonzero>48000*2
r={"captured_bytes":len(data),"nonzero_float32_samples":nonzero,"sample_rate":48000,"channels":2,"sha256":hashlib.sha256(data).hexdigest(),"fixture":True,"synthetic_paced_sink":True}
(d/"capture-evidence.json").write_text(json.dumps(r,indent=2)+"\n")
print(r)
PY
echo 'Actual SourceHost -> expired URL -> refresh -> HTTP decode -> next local track validated (Linux synthetic virtual sink).'
