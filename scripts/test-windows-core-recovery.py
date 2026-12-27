"""Windows process regression. Requires psutil and an idle, unlocked test desktop.

Copy just the binaries and portable marker. Never launch from the user's
working profile. Verify that only our GUI's own bound child is restarted.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import wave

import psutil


def exercise(bundle, root):
    ui = root / "ListenFreeNext.exe"
    core = root / "listenfree-core.exe"
    profile = root / "core-test"
    profile.mkdir()
    for name in (ui.name, core.name, "listenfree-sourcehost.exe", "ListenFreeNext.portable"):
        shutil.copyfile(bundle / name, root / name)
    if (root / "ListenFreeNext.portable").read_bytes() != b"ListenFree Next Preview portable v1\n":
        raise ValueError("Missing portable marker")
    sample = root / "clock.wav"
    with wave.open(str(sample), "wb") as stream:
        stream.setparams((2, 2, 48000, 0, "NONE", ""))
        stream.writeframes(bytes(4 * 48000 * 30))
    env = dict(os.environ, LISTENFREE_CORE_PROFILE=str(profile), LISTENFREE_CORE_MODE="local")
    env.pop("LISTENFREE_PREVIEW_RESTART_HANDOFF", None)
    env.pop("DEVICE_PROVIDER", None)

    def launch():
        return subprocess.Popen([ui], cwd=root, env=env)

    def request(op, replace_from=None, **fields):
        payload = {"action": {"op": op, **fields}}
        if replace_from:
            payload.update(expected_revision=replace_from["queue_revision"],
                           expected_instance=replace_from["instance"])
        data = json.dumps(payload)
        proc = subprocess.run([core, "request", profile], cwd=root, input=data,
                              capture_output=True, encoding="utf-8", timeout=5)
        if proc.returncode:
            return None
        reply = json.loads(proc.stdout)
        if not reply["accepted"]:
            raise RuntimeError(f"Rejected command {op}")
        return reply.get("snapshot")

    def wait_for(check, timeout=15):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            state = request("snapshot")
            if state and check(state):
                return state
            time.sleep(.15)
        raise TimeoutError("Playback core did not reach the expected state")

    def owned_child(snapshot):
        child = psutil.Process(snapshot["process_id"])
        if child.ppid() != gui.pid or not core.samefile(child.exe()):
            raise RuntimeError("Not this test GUI's playback child")
        return child

    gui = launch()
    try:
        first = wait_for(lambda s: s.get("catalog_profile"))
        host = owned_child(first)
        time.sleep(2)
        assert gui.poll() is None
        request("replace", replace_from=first, paths=[str(sample)], index=0)
        playing = wait_for(lambda s: s["state"] == "Playing" and s["position_ms"] > 1000)
        host.kill()
        host.wait(timeout=5)
        recovered = wait_for(lambda s: s["instance"] != first["instance"])
        second = owned_child(recovered)
        assert recovered["catalog_profile"] == playing["catalog_profile"]
        assert recovered["state"] != "Playing" and gui.poll() is None
        assert len(recovered["queue"]) == 1
        print("PASS: failed GUI child replaced, catalog rebound and queue restored without autoplay")
        request("play")
        resumed = wait_for(lambda s: s["state"] == "Playing" and s["position_ms"] > 300)
        gui.kill()
        gui.wait(timeout=5)
        advanced = wait_for(lambda s: s["position_ms"] > resumed["position_ms"] + 1200)
        assert advanced["instance"] == recovered["instance"]
        gui = launch()
        time.sleep(2)
        assert gui.poll() is None and request("snapshot")["instance"] == advanced["instance"]
        print("PASS: GUI terminated, clock advanced and relaunched GUI reused the same host")
        request("shutdown")
        second.wait(timeout=5)
        time.sleep(2)
        assert request("snapshot") is None
        print("PASS: explicit shutdown left no host")
    finally:
        if gui.poll() is None:
            gui.terminate()
            gui.wait(timeout=5)
        if request("snapshot"):
            request("shutdown")
        time.sleep(.8)


if __name__ == "__main__":
    if sys.platform != "win32" or len(sys.argv) != 2:
        sys.exit("Usage on Windows: python test-windows-core-recovery.py <bundle>")
    if any(p.info["name"] == "ListenFreeNext.exe" for p in psutil.process_iter(["name"])):
        sys.exit("Close the current ListenFree Next UI before running this test")
    with tempfile.TemporaryDirectory(prefix="listenfree-recovery-") as temp:
        exercise(Path(sys.argv[1]).resolve(strict=True), Path(temp).resolve())
