#!/usr/bin/env python3
"""Actual independent listening history regression using only synthetic tones.

Use an existing isolated audio endpoint (PulseAudio null sink or WASAPI).
The binary is copied into a temporary verified portable directory. No private
profile, song, token, source account or external network is accessed.
"""
import array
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
                               for n in range(12 * rate) for _ in range(2)))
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
    migration = pathlib.Path(__file__).resolve().parents[1] / "rust/listenfree/migrations/20260908000000_listen_stats.sql"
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


    def history():
        with sqlite3.connect(db) as con:
            return con.execute("SELECT track_key, seconds FROM listen_event ORDER BY id").fetchall()

    def wait_rows(minimum):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            rows = history()
            if len(rows) >= minimum:
                return rows
            time.sleep(.1)
        raise AssertionError("history writer did not persist rows")

    def totals(rows, path):
        return sum(seconds for key, seconds in rows if key == "local:" + str(path))

    def no_autoplay():
        return request("snapshot")["state"] != "Playing"

    try:
        # Exact original listen-statistics migration; unrelated library rows
        # remain untouched and provide the real metadata join columns.
        with sqlite3.connect(db) as con:
            con.execute("CREATE TABLE album (id INTEGER PRIMARY KEY, title TEXT)")
            con.execute("CREATE TABLE track (id INTEGER PRIMARY KEY, location TEXT NOT NULL, album_id INTEGER, duration INTEGER NOT NULL, title TEXT, artist_names TEXT)")
            con.executemany("INSERT INTO album VALUES (?,?)", [(201, "Diagnostic Album A"), (202, "Diagnostic Album B")])
            con.executemany("INSERT INTO track VALUES (?,?,?,?,?,?)", [
                (101, str(first), 201, 12, "Diagnostic Song A", "Diagnostic Artist"),
                (102, str(second), 202, 12, "Diagnostic Song B", "Diagnostic Artist"),
            ])
            con.executescript(migration.read_text())
        # A standalone core must never write to sibling GUI history, even if
        # that exact portable profile exists on disk.
        cli("ensure")
        initial = request("snapshot")
        assert not initial.get("history_owned") and not initial.get("idle_power_owned")
        request("replace", paths=[str(first)], index=0, expected_revision=initial["queue_revision"])
        until(lambda v: v["state"] == "Playing" and v["position_ms"] >= 2500)
        request("pause")
        shutdown()
        assert history() == []
        cli("ensure-library")
        initial = request("snapshot")
        assert initial.get("catalog_profile") and initial.get("history_owned")
        assert bool(initial.get("idle_power_owned")) == (sys.platform == "win32")
        request("volume", value=.15)
        request("replace", paths=[str(first), str(second)], index=0, expected_revision=initial["queue_revision"])
        until(lambda v: v["state"] == "Playing" and v["position_ms"] >= 200)
        # No authenticated viewers exist across this interval.
        time.sleep(3.1)
        active = request("snapshot")
        assert active["state"] == "Playing" and active["position_ms"] >= 2800
        request("pause")
        rows1 = wait_rows(1)
        a1 = totals(rows1, first)
        assert 2 <= a1 <= 4, rows1
        # Paused duration and a large paused reposition may not count.
        paused = request("snapshot")
        request("seek", position_ms=6500, expected_uid=paused["current_uid"])
        time.sleep(2)
        assert history() == rows1
        request("play")
        time.sleep(2.6)
        now = request("snapshot")
        assert now["state"] == "Playing" and now["current_path"] == str(first)
        request("next")
        until(lambda v: v["state"] == "Playing" and v["current_path"] == str(second))
        rows2 = wait_rows(len(rows1) + 1)
        a2 = totals(rows2, first)
        assert a1 + 1 <= a2 <= a1 + 4, rows2
        # Disconnect again, and shut down while genuinely playing. The final
        # partial row must be flushed before removal of the private endpoint.
        time.sleep(3.1)
        assert request("snapshot")["position_ms"] >= 2800
        shutdown()
        final_rows = history()
        assert 2 <= totals(final_rows, second) <= 4, final_rows
        assert totals(final_rows, first) == a2
        assert len(final_rows) == len(rows2) + 1
        assert set(key for key, _ in final_rows) == {"local:" + str(first), "local:" + str(second)}
        with sqlite3.connect(db) as con:
            meta = con.execute("SELECT title, artist, album FROM listen_track_meta ORDER BY title").fetchall()
            assert meta == [("Diagnostic Song A", "Diagnostic Artist", "Diagnostic Album A"),
                            ("Diagnostic Song B", "Diagnostic Artist", "Diagnostic Album B")], meta
            assert con.execute("SELECT id, title FROM track ORDER BY id").fetchall() == [(101,"Diagnostic Song A"),(102,"Diagnostic Song B")]
        cli("ensure-library")
        assert no_autoplay()
        time.sleep(.8)
        shutdown()
        assert history() == final_rows, "restart or reconnect counted time twice"
        print("PASS: actual client-free playback history, pause/seek exclusion, track metadata, shutdown partial-row flush, no duplicates on restart; seconds A=%d B=%d" % (a2, totals(final_rows, second)))
    finally:
        shutdown()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: test-listenfree-core-history.py <absolute-core-executable>")
    with tempfile.TemporaryDirectory(prefix="lf-core-history-") as tmp:
        exercise(pathlib.Path(sys.argv[1]).resolve(strict=True), pathlib.Path(tmp).resolve())
