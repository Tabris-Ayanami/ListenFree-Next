"""Isolated playback core test fixtures and process lifetime checks."""
import array
import math
import os
import sys
import wave


def stop_host(request, executable):
    """The IPC endpoint disappears before Windows releases the executable."""
    if sys.platform != "win32":
        request("shutdown")
        return
    import psutil
    process = psutil.Process(request("snapshot")["process_id"])
    if not executable.samefile(process.exe()):
        raise RuntimeError("Unexpected test core executable")
    request("shutdown")
    process.wait(timeout=10)


def write_sample(path, frequency, *, seconds, channels=2, amplitude=3500):
    """Keep the decoder, sample clock and EOF identical during quiet checks."""
    rate = 48_000
    if os.environ.get("LISTENFREE_TEST_SILENT") == "1":
        data = bytes(rate * seconds * channels * 2)
    else:
        frames = array.array("h", (
            int(amplitude * math.sin(2 * math.pi * frequency * n / rate))
            for n in range(seconds * rate) for _ in range(channels)
        ))
        if sys.byteorder != "little":
            frames.byteswap()
        data = frames.tobytes()
    with wave.open(str(path), "wb") as output:
        output.setparams((channels, 2, rate, 0, "NONE", "not compressed"))
        output.writeframes(data)
