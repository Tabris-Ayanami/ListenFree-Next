#!/usr/bin/env python3
"""Exercise the real core auto-start / reconnect path without an audio device.

No media, credentials, personal profile, or UI / GPU is used. The actual core
process is launched by independent short-lived clients, then explicitly stopped.
"""
from pathlib import Path
import json
import subprocess
import sys
import tempfile
import time


def exercise(executable: Path, profile: Path):
    def call(verb):
        return subprocess.run([str(executable), verb, str(profile)], capture_output=True,
                              text=True, timeout=25, check=True)
    def request(op, **fields):
        guards = {k: fields.pop(k) for k in list(fields)
                  if k in ("known_revision", "expected_instance", "expected_revision", "expected_uid")}
        result = subprocess.run([str(executable), "request", str(profile)],
                                input=json.dumps({"action": {"op": op, **fields}, **guards}),
                                capture_output=True, text=True, timeout=25)
        assert result.returncode == 0, (op, result.stderr)
        reply = json.loads(result.stdout)
        assert reply["accepted"], reply.get("message")
        return reply["snapshot"]
    endpoint = profile / "listenfree-core" / "endpoint-v1.json"
    launched = []
    try:
        # Eight authenticated launch clients race; all must succeed, then exit.
        launched = [subprocess.Popen([str(executable), "ensure", str(profile)],
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
                    for _ in range(8)]
        for worker in launched:
            out, err = worker.communicate(timeout=25)
            assert worker.returncode == 0, (out, err)
        first = request("snapshot")
        assert first["state"] == "Stopped"
        assert first["version"] >= 2
        request("volume", expected_instance=first["instance"], value=.23)
        time.sleep(.15)
        # Every startup client is gone; a later process must reattach to exactly
        # the same live instance, not replace the authoritative queue/state.
        call("ensure")
        second = request("snapshot")
        assert second["instance"] == first["instance"]
        assert abs(second["volume"] - .23) < .001, second["volume"]
        duplicate = subprocess.run([str(executable), "serve", str(profile)],
                                   capture_output=True, timeout=10)
        assert duplicate.returncode != 0, "second host acquired exclusive lock"
        request("shutdown")
        for _ in range(100):
            if not endpoint.exists():
                break
            time.sleep(.05)
        assert not endpoint.exists(), "explicit shutdown failed"
        call("ensure")
        third = request("snapshot")
        assert third["instance"] != first["instance"], "restart reused old instance"
        assert third["state"] == "Stopped", "restart unexpectedly autoplayed"
        print("PASS: eight concurrent startup clients, one live core, state survives client exit, duplicate rejected, new instance after shutdown")
    finally:
        for worker in launched:
            if worker.poll() is None:
                worker.terminate()
                worker.wait(timeout=10)
        if endpoint.exists():
            request("shutdown")
            for _ in range(100):
                if not endpoint.exists():
                    break
                time.sleep(.05)
        if endpoint.exists():
            raise RuntimeError("core endpoint was not removed")


def blocked_host(executable: Path, profile: Path):
    # On Unix the production File::try_lock uses flock. A live holder with no
    # endpoint must not cause a second core to be started or a lock to be removed.
    if sys.platform == "win32":
        return
    import fcntl
    state = profile / "listenfree-core"
    state.mkdir(mode=0o700)
    lock = state / "host.lock"
    lock.touch(mode=0o600)
    with lock.open("r+b") as holder:
        fcntl.flock(holder.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        result = subprocess.run([str(executable), "ensure", str(profile)],
                                capture_output=True, text=True, timeout=20)
        assert result.returncode != 0, "ensure ignored live host lock"
        assert "did not authenticate" in result.stderr, result.stderr
        assert not (state / "endpoint-v1.json").exists(), "second host was launched"
        assert lock.exists(), "host lock file was removed"
    # Stale lock files must not prevent a subsequent verified startup.
    exercise(executable, profile)
    print("PASS: held OS host lock without endpoint blocks startup; released lock allows recovery")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: test-listenfree-core-autostart.py <absolute-core-executable>")
    exe = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="listenfree-launch-") as temp:
        exercise(exe, Path(temp).resolve())
    if sys.platform != "win32":
        with tempfile.TemporaryDirectory(prefix="listenfree-locked-") as temp:
            blocked_host(exe, Path(temp).resolve())
