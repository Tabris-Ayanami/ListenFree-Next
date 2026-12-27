"""Windows developer acceptance for the actual LPAC launcher.
Synthetic file/socket only; no ACL edits, network exceptions or personal data.
Build SourceHost before running. A failure means keep third-party sources disabled.
"""
import json
import os
from pathlib import Path
import queue
import socket
import subprocess
import sys
import tempfile
import threading
import ctypes
import uuid
import time

assert os.name == "nt", "Windows-only acceptance; cross-link is not isolation evidence"
exe = str(Path(sys.argv[1]).resolve())
# Direct worker invocation outside the isolated job must not emit hello.
for flag in ("--sandbox-worker", "--sandbox-probe-worker"):
    p = subprocess.run([exe, flag], input=b"", capture_output=True, timeout=5)
    assert p.returncode != 0 and not p.stdout and not p.stderr, flag

with tempfile.TemporaryDirectory(prefix="listenfree-sandbox-test-") as directory:
    sentinel = Path(directory) / "synthetic.txt"
    sentinel.write_text("private synthetic sentinel", encoding="utf-8")
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen(4)
        listener.settimeout(2)
        host, port = listener.getsockname()
        assert sentinel.read_text(encoding="utf-8") == "private synthetic sentinel"
        # Prove the parent's baseline can access both resources before firing probe.
        with socket.create_connection((host, port), timeout=2):
            conn, _ = listener.accept()
            conn.close()
        p = subprocess.run([exe, "--sandbox-probe"], input=json.dumps({
            "sentinel": str(sentinel), "loopback": f"{host}:{port}"
        }).encode() + b"\n", capture_output=True, timeout=20)
        assert p.returncode == 0 and not p.stderr, "sandbox launch/probe failed; no fallback"
        result = json.loads(p.stdout)
        network = result.pop("network")
        assert network in {"connect_denied", "winsock_denied", "winsock_unavailable_10107"}, network
        assert result == {"file_denied": True, "child_denied": True, "in_job": True}
        print(f"LPAC network probe: {network}", flush=True)
        listener.settimeout(0.25)
        try:
            conn, _ = listener.accept()
        except TimeoutError:
            pass
        else:
            conn.close()
            raise AssertionError("isolated worker connected to private listener")
        assert sentinel.read_text(encoding="utf-8") == "private synthetic sentinel"

# Wrapper kill must close inherited worker stdout immediately, not 15 seconds
# later at the watchdog; child is held waiting on stdin after its hello.
nonce = uuid.uuid4().hex
p = subprocess.Popen([exe, "--sandboxed", nonce], stdin=subprocess.PIPE,
                     stdout=subprocess.PIPE, stderr=subprocess.PIPE)
events = queue.Queue()
def read_worker():
    for line in p.stdout:
        events.put(line)
    events.put(None)
threading.Thread(target=read_worker, daemon=True).start()
try:
    hello = json.loads(events.get(timeout=8))
    assert hello["type"] == "hello" and hello["isolation"] == "windows-lpac-job"
    p.kill()
    p.wait(timeout=3)
    assert events.get(timeout=4) is None, "worker or inherited handles survived wrapper"
finally:
    if p.poll() is None:
        p.kill()
        p.wait(timeout=3)
    p.stdin.close()
    # Only the exact random, test-owned container is removed, never a guessed
    # or previously installed profile. Wrapper kill intentionally skips Drop.
    delete = ctypes.WinDLL("userenv").DeleteAppContainerProfile
    delete.argtypes = [ctypes.c_wchar_p]
    delete.restype = ctypes.c_long
    for _ in range(20):
        status = delete("ListenFreeNext.SourceHost." + nonce) & 0xffffffff
        if status in (0, 0x80070490):
            break
        time.sleep(0.15)
    else:
        raise AssertionError(f"synthetic test profile cleanup failed: {status:08x}")
print("Windows LPAC native probe and job-close passed; testing real protocol next")
subprocess.run([sys.executable, str(Path(__file__).with_name("smoke.py")), exe, "--sandboxed"],
               check=True, timeout=240)
