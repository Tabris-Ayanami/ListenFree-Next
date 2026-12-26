#!/usr/bin/env python3
"""Actual independent playback/catalog regression using only synthetic tones.

Use an existing isolated audio endpoint (PulseAudio null sink or WASAPI).
The binary is copied into a temporary verified portable directory. No private
profile, song, token, source account or external network is accessed.
"""
import array
import hashlib
import json
import math
import pathlib
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import wave


def tone(path, frequency):
    rate = 48000
    frames = array.array("h", (int(3500 * math.sin(2 * math.pi * frequency * n / rate))
                               for n in range(6 * rate) for _ in range(2)))
    if sys.byteorder != "little":
        frames.byteswap()
    with wave.open(str(path), "wb") as f:
        f.setparams((2, 2, rate, 0, "NONE", "not compressed"))
        f.writeframes(frames.tobytes())


def exercise(executable, root):
    bundle = root / "bundle"
    bundle.mkdir()
    core = bundle / executable.name
    shutil.copy2(executable, core)
    (bundle / "ListenFreeNext.portable").write_bytes(b"ListenFree Next Preview portable v1\n")
    gui = bundle / "ListenFreeNextPreview-data"
    gui.mkdir()
    (gui / ".listenfree-next-preview-profile").write_bytes(b"ListenFree Next Preview profile v1\n")
    data = gui / "data"
    data.mkdir()
    (gui / "logs").mkdir()
    profile = root / "core-profile"
    profile.mkdir()
    db = data / "library.db"
    endpoint = profile / "listenfree-core" / "endpoint-v1.json"
    first, second = root / "first.wav", root / "second.wav"
    tone(first, 233)
    tone(second, 397)
    instance = None

    def cli(verb, ok=True):
        done = subprocess.run([str(core), verb, str(profile)],
                              capture_output=True, text=True, timeout=25)
        assert (done.returncode == 0) == ok, done.stderr

    def request(op, accepted=True, expected_instance=None, **args):
        nonlocal instance
        guards = {k: args.pop(k) for k in list(args)
                  if k in ("known_revision", "expected_revision", "expected_uid")}
        if expected_instance is not None:
            guards["expected_instance"] = expected_instance
        elif instance is not None:
            guards["expected_instance"] = instance
        done = subprocess.run([str(core), "request", str(profile)],
                              input=json.dumps({"action": {"op": op, **args}, **guards}),
                              capture_output=True, text=True, timeout=15, check=True)
        reply = json.loads(done.stdout)
        assert reply["accepted"] == accepted, reply.get("message")
        result = reply["snapshot"]
        if result:
            instance = result["instance"]
        return result

    def until(predicate, timeout=15):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            state = request("snapshot")
            if predicate(state):
                return state
            time.sleep(.1)
        raise AssertionError("playback state did not converge: " + str(state))

    def shutdown():
        nonlocal instance
        if endpoint.exists():
            request("shutdown")
        for _ in range(100):
            if not endpoint.exists():
                instance = None
                return
            time.sleep(.05)
        raise AssertionError("core did not remove its own endpoint")

    try:
        cli("ensure")
        standalone = request("snapshot")
        assert standalone.get("catalog_profile") is None
        request("mode", accepted=False, mode="Endless")
        request("local", accepted=False, control={"command": "toggle_endless"})
        cli("ensure-library", ok=False)
        assert request("snapshot")["instance"] == standalone["instance"]
        shutdown()
        cli("ensure-library")
        initial = request("snapshot")
        assert initial.get("catalog_profile") and initial.get("authorized_source_profile") is None
        assert not db.exists(), "read-only core must not create or migrate a missing catalog"
        # Simulate a GUI importing its library *after* the independent process
        # started. The real production SQL reads these columns from track.
        with sqlite3.connect(db) as con:
            con.execute("CREATE TABLE track (id INTEGER PRIMARY KEY, location TEXT NOT NULL, album_id INTEGER, duration INTEGER NOT NULL)")
            con.executemany("INSERT INTO track VALUES (?,?,?,?)", [
                (101, str(first), 201, 6),
                (102, str(second), 202, 6),
                (103, str(root / "missing.wav"), None, 6),
                (104, "https://invalid.example/never-request", None, 6),
            ])
        fingerprint = hashlib.sha256(db.read_bytes()).hexdigest()
        request("volume", value=.15)
        request("local", control={"command": "toggle_endless"})
        assert request("snapshot")["mode"] == "Endless"
        request("replace", paths=[str(first)], index=0, expected_revision=initial["queue_revision"])
        playing = until(lambda s: s["state"] == "Playing" and s["position_ms"] >= 120)
        assert playing["current_path"] == str(first)
        # Disconnect every client across the entire natural end boundary.
        time.sleep(max(0, (playing["duration_ms"] - playing["position_ms"]) / 1000) + .5)
        appended = until(lambda s: s["state"] == "Playing" and s["current_path"] == str(second))
        assert appended["instance"] == initial["instance"]
        assert len(appended["queue"]) == 2
        assert appended["queue"][1]["db_id"] == 102 and appended["queue"][1]["album_id"] == 202
        cli("ensure-library")
        assert request("snapshot")["instance"] == initial["instance"]
        # Toggle the mode away before the next natural boundary. A prepared
        # candidate must not be added to the queue after the mode is canceled.
        request("mode", mode="StopAfterCurrent")
        current = request("snapshot")
        request("seek", position_ms=5500, expected_uid=current["current_uid"])
        stopped = until(lambda s: s["state"] == "Stopped")
        assert len(stopped["queue"]) == 2
        # Explicit mode is core-owned and durable; no autoplay on restart.
        request("mode", mode="Endless")
        shutdown()
        cli("ensure-library")
        restored = request("snapshot")
        assert restored["instance"] != initial["instance"] and restored["mode"] == "Endless"
        assert restored["state"] != "Playing"
        assert hashlib.sha256(db.read_bytes()).hexdigest() == fingerprint, "read-only core modified database"
        print("PASS: catalog-free guard, real GUI-profile binding, late SQLite catalog, client-free actual EOF continuation with DB IDs, mode cancellation, persisted mode, unchanged catalog")
    finally:
        shutdown()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: test-listenfree-core-endless.py <absolute-core-executable>")
    with tempfile.TemporaryDirectory(prefix="lf-core-endless-") as tmp:
        exercise(pathlib.Path(sys.argv[1]).resolve(strict=True), pathlib.Path(tmp).resolve())
