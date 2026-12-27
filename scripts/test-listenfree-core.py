#!/usr/bin/env python3
"""Exercise the actual standalone playback binary with owned diagnostic tones.

Run with a working default audio device, e.g. a virtual PulseAudio sink on Linux
or WASAPI on Windows. The playback clock and queue are checked; audible output
and device-specific latency are separate acceptance criteria. No actual music,
credentials, GUI profile, network media, or non-temporary files are used.
"""
import array
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import wave


def tone(path, frequency, channels):
    rate = 48_000
    frames = array.array("h", (int(6500 * math.sin(2 * math.pi * frequency * n / rate))
                               for n in range(5 * rate) for _ in range(channels)))
    if sys.byteorder != "little":
        frames.byteswap()
    with wave.open(str(path), "wb") as output:
        output.setparams((channels, 2, rate, 0, "NONE", "not compressed"))
        output.writeframes(frames.tobytes())


def exercise(executable, profile, log, channels):
    endpoint = profile / "listenfree-core" / "endpoint-v1.json"
    instance = None
    host = None

    def launch():
        nonlocal host
        host = subprocess.Popen([str(executable), "serve", str(profile)],
                                stdout=log, stderr=subprocess.STDOUT)
        for _ in range(100):
            if host.poll() is not None:
                raise RuntimeError(f"host terminated ({host.returncode})")
            if endpoint.is_file():
                return
            time.sleep(.1)
        raise RuntimeError("host endpoint unavailable")

    def request(op, accepted=True, expected_instance=None, **args):
        nonlocal instance
        guards = {k: args.pop(k) for k in list(args)
                  if k in ("known_revision", "expected_revision", "expected_uid")}
        if expected_instance is not None:
            guards["expected_instance"] = expected_instance
        elif instance is not None:
            guards["expected_instance"] = instance
        completed = subprocess.run(
            [str(executable), "request", str(profile)],
            input=json.dumps({"action": {"op": op, **args}, **guards}),
            encoding="utf-8", capture_output=True, timeout=15, check=True)
        reply = json.loads(completed.stdout)
        assert reply["accepted"] == accepted, reply.get("message")
        snapshot = reply["snapshot"]
        if snapshot:
            instance = snapshot["instance"]
        return snapshot

    def wait_for(predicate, timeout=15):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            state = request("snapshot")
            if predicate(state):
                return state
            time.sleep(.12)
        raise RuntimeError(f"playback state did not converge: {state}")

    def shutdown():
        nonlocal host
        request("shutdown")
        assert host.wait(timeout=15) == 0
        assert not endpoint.exists()
        host = None

    paths = []
    for i, hz in enumerate((233, 397, 571)):
        target = profile / f"diagnostic-{i}.wav"
        tone(target, hz, channels)
        paths.append(str(target))
    try:
        launch()
        initial = request("snapshot")
        assert initial["version"] >= 3, "relative controls require protocol v3 or newer"
        assert not initial.get("background_hotkeys_supported", False)
        # A standalone diagnostic core has no bound GUI settings or tray.
        request("claim_background_hotkeys", accepted=False, lease=[1]*16,
                bindings=["Ctrl+Alt+F5","Ctrl+Alt+Left","Ctrl+Alt+Right","Ctrl+Alt+Up","Ctrl+Alt+Down"])
        request("release_background_hotkeys", accepted=False, lease=None)
        duplicate = subprocess.run([str(executable), "serve", str(profile)],
                                   capture_output=True, timeout=5)
        assert duplicate.returncode != 0, "second host unexpectedly started"
        request("volume", value=.8)
        for _ in range(6):
            request("adjust_volume", delta=.05)
        for _ in range(3):
            request("adjust_volume", delta=-.05)
        assert abs(request("snapshot")["volume"] - .85) < 1e-9
        request("adjust_volume", accepted=False, delta=2.)
        request("volume", value=.1)
        request("replace", paths=paths, index=0,
                expected_revision=initial["queue_revision"])
        first = wait_for(lambda s: s["state"] == "Playing" and s["position_ms"] > 50)
        assert first["current_path"] == paths[0]
        assert request("snapshot", known_revision=first["queue_revision"])["queue"] is None
        # No request/client process remains alive across the natural boundary.
        time.sleep(max(0, (first["duration_ms"] - first["position_ms"]) / 1000) + .5)
        second = wait_for(lambda s: s["current_path"] == paths[1] and
                         s["state"] == "Playing")
        assert second["instance"] == first["instance"]
        print("PASS: automatic next track while all clients are disconnected")
        request("toggle_play_pause")
        wait_for(lambda s: s["state"] == "Paused")
        request("toggle_play_pause")
        wait_for(lambda s: s["state"] == "Playing")
        request("toggle_play_pause")
        paused = wait_for(lambda s: s["state"] == "Paused")
        time.sleep(.3)
        still = request("snapshot")
        assert abs(still["position_ms"] - paused["position_ms"]) < 200
        request("seek", position_ms=2000, expected_uid=still["current_uid"])
        seek = wait_for(lambda s: abs(s["position_ms"] - 2000) < 300)
        request("seek", accepted=False, position_ms=1000, expected_uid=first["current_uid"])
        old_revision = seek["queue_revision"]
        removed = request("remove", index=0, expected_revision=old_revision)
        assert [x["path"] for x in removed["queue"]] == paths[1:]
        stale = request("remove", accepted=False, index=0, expected_revision=old_revision)
        assert len(stale["queue"]) == 2
        # Manual next/previous use the same actual decoder queue.
        request("play")
        request("next")
        wait_for(lambda s: s["current_path"] == paths[2] and s["state"] == "Playing")
        request("previous")
        wait_for(lambda s: s["current_path"] == paths[1])
        request("pause")
        request("seek", position_ms=1800, expected_uid=request("snapshot")["current_uid"])
        saved = wait_for(lambda s: s["state"] == "Paused" and
                         abs(s["position_ms"] - 1800) < 300)
        assert saved.get("tray_owned") is False, "standalone diagnostic acquired a GUI tray"
        old_instance = saved["instance"]
        shutdown()
        launch()
        restored = wait_for(lambda s: s["state"] == "Paused" and
                            s["current_path"] == saved["current_path"])
        assert restored["instance"] != old_instance
        assert abs(restored["volume"] - .1) < 1e-6
        assert abs(restored["position_ms"] - saved["position_ms"]) < 400
        assert [x["path"] for x in restored["queue"]] == paths[1:]
        stale = request("remove", accepted=False, index=0,
                        expected_revision=restored["queue_revision"],
                        expected_instance=old_instance)
        assert len(stale["queue"]) == 2, "stale host instance mutated restored queue"
        # Formal GUI control wire preserves local library IDs and exact slot
        # semantics, rather than turning every song into anonymous paths.
        entry = {"path": paths[0], "db_id": 101, "album_id": 201, "duration_s": 5}
        request("shutdown", accepted=False, expected_instance=old_instance)
        assert host.poll() is None, "stale explicit quit stopped the replacement core"
        request("volume", accepted=False, value=.7, expected_instance=old_instance)
        request("local", accepted=False, expected_instance=old_instance,
                control={"command": "position_broadcast", "active": True})
        revision = request("snapshot")["queue_revision"]
        added = request("local", expected_revision=revision,
                        control={"command": "insert", "items": [entry], "index": 0})
        assert added["queue"][0]["db_id"] == 101
        assert added["queue"][0]["album_id"] == 201
        assert added["queue"][0]["duration_s"] == 5
        rejected = request("local", accepted=False, expected_revision=revision,
                           control={"command": "remove_many", "indices": [0]})
        assert len(rejected["queue"]) == 3
        moved = request("local", expected_revision=added["queue_revision"],
                        control={"command": "move_many", "indices": [0], "to": 2})
        assert moved["queue"][2]["db_id"] == 101
        reverted = request("local", expected_revision=moved["queue_revision"],
                           control={"command": "undo"})
        assert reverted["queue"][0]["db_id"] == 101
        active = request("local", expected_revision=reverted["queue_revision"],
                         control={"command": "activate", "item": entry, "replacement": None})
        current = wait_for(lambda s: s["current_path"] == paths[0] and s["state"] == "Playing")
        assert current["queue"][current["queue_position"]]["db_id"] == 101
        request("local", control={"command": "shuffle", "enabled": True})
        assert request("snapshot")["mode"] == "Shuffle"
        request("local", control={"command": "cycle_mode"})
        assert request("snapshot")["mode"] == "StopAfterCurrent"
        request("local", control={"command": "cycle_mode"})
        assert request("snapshot")["mode"] == "LoopAll"
        request("local", control={"command": "equalizer", "settings": {"enabled": False, "volume_compensation": False, "bands": []}})
        request("local", control={"command": "position_broadcast", "active": True})
        request("local", accepted=False, control={"command": "enqueue", "items": [
            {"path": "https://example.invalid/media", "db_id": None, "album_id": None, "duration_s": None}]})
        shutdown()
        print("PASS: real decoder, seek, pause, manual next/previous, queue revisions, "
              "host identity, persisted restart and local GUI command contract")
    finally:
        if host is not None and host.poll() is None:
            try:
                shutdown()
            except Exception:
                if host is not None:
                    host.terminate()
                    host.wait(timeout=5)


def main():
    if len(sys.argv) not in (2, 3) or (len(sys.argv) == 3 and sys.argv[2] not in ("1", "2")):
        raise SystemExit("usage: python test-listenfree-core.py <path-to-listenfree-core> [1|2 channels]")
    channels = int(sys.argv[2]) if len(sys.argv) == 3 else 2
    executable = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="listenfree-core-test-") as tmp:
        root = Path(tmp)
        with (root / "host.log").open("w+b") as log:
            try:
                exercise(executable, root, log, channels)
            except Exception:
                log.seek(0)
                print(log.read().decode("utf-8", errors="replace"), file=sys.stderr)
                raise


if __name__ == "__main__":
    main()
