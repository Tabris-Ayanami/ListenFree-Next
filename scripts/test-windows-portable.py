"""Exercise the default Windows GUI on a fresh private library and after an update.

Usage: python scripts/test-windows-portable.py NEW_BUNDLE [OLDER_BUNDLE]
Requires psutil and PowerShell. The previous build, if supplied, initializes
the database. Only the test's own temporary binaries and silent WAVs are used.
"""
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import wave

import psutil


def inspect(db):
    with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True, timeout=.25)) as c:
        return (c.execute("SELECT id,title FROM track ORDER BY id").fetchall(),
                c.execute("SELECT version FROM _sqlx_migrations WHERE success ORDER BY version").fetchall())


def launch(app, db, attempt):
    if any((p.info["name"] or "").lower() == "listenfreenext.exe"
           for p in psutil.process_iter(["name"])):
        raise RuntimeError("Close the existing Next UI before running this test")
    log = db.parents[1] / "logs" / "meliora.log"
    if log.exists():
        log.rename(log.with_name(f"before-{attempt}.log"))
    env = dict(os.environ, MELIORA_LOG="info,symphonia=warn")
    for key in ("LISTENFREE_CORE_PROFILE", "LISTENFREE_CORE_MODE",
                "LISTENFREE_PREVIEW_RESTART_HANDOFF", "DEVICE_PROVIDER"):
        env.pop(key, None)
    proc = subprocess.Popen([app / "ListenFreeNext.exe"], env=env, cwd=app)
    try:
        limit = time.monotonic() + 40
        while time.monotonic() < limit and proc.poll() is None:
            time.sleep(.25)
            if not log.exists() or not db.exists():
                continue
            text = log.read_text(encoding="utf-8", errors="replace")
            if "[startup] first frame" not in text or "Opened device:" not in text:
                continue
            try:
                rows, versions = inspect(db)
            except sqlite3.OperationalError:
                continue
            if len(rows) == 24:
                break
        else:
            raise RuntimeError("First frame, audio output or scan did not complete")
        time.sleep(1)
        if proc.poll() is not None:
            raise RuntimeError("Unexpected GUI exit")
        lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
        errors = [line for line in lines if " ERROR " in line]
        cursor = [line for line in errors if "unable to get cursor position" in line]
        if cursor:
            print("WARNING: desktop cursor unavailable. No interactive verification.")
        if len(errors) > len(cursor):
            raise RuntimeError("Unexpected errors in the isolated application log")
        frame = next(line.split()[0] for line in lines if "[startup] first frame" in line)
        print(f"Run {attempt}: internal frame marker {frame}, {len(rows)} tracks, "
              f"{len(versions)} migrations, audio device opened")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=10)
    return rows, versions


def exercise(root, builds):
    app = root / "ListenFree Next"
    script = Path(__file__).resolve().with_name("update-listenfree-portable.ps1")
    shell = shutil.which("pwsh") or shutil.which("powershell")
    music = root / "测试曲库"
    music.mkdir()
    for i in range(24):
        with wave.open(str(music / f"诊断 {i:02}.wav"), "wb") as wav:
            wav.setparams((2, 2, 48000, 0, "NONE", ""))
            wav.writeframes(bytes((48000 + i * 2400) * 4))
    profile = app / "ListenFreeNextPreview-data"
    data = profile / "data"
    db = data / "library.db"
    for attempt, build in enumerate(builds, start=1):
        subprocess.run([shell, "-NoProfile", "-NonInteractive", "-File", script,
                        "-Bundle", build, "-Destination", app], check=True, stdout=subprocess.DEVNULL)
        if attempt == 1:
            data.mkdir(parents=True)
            (profile / ".listenfree-next-preview-profile").write_bytes(b"ListenFree Next Preview profile v1\n")
            (data / "settings.json").write_text(json.dumps({"scanning": {"paths": [str(music)]}}),
                                                encoding="utf-8")
        rows, versions = launch(app, db, attempt)
        if attempt == 1:
            expected, previous = rows, versions
        assert expected == rows and set(previous) <= set(versions)
        assert inspect(db) == (rows, versions)
    with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as c:
        assert c.execute("PRAGMA quick_check").fetchall() == [("ok",)]
        assert not c.execute("PRAGMA foreign_key_check").fetchall()
    print("PASS: abrupt exits, portable update, exact track identities and SQLite checks")


if __name__ == "__main__":
    if sys.platform != "win32" or len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    targets = [Path(arg).resolve(strict=True) for arg in sys.argv[1:]]
    with tempfile.TemporaryDirectory(prefix="lf-portable-") as temp:
        exercise(Path(temp).resolve(), [targets[-1], targets[0]])
