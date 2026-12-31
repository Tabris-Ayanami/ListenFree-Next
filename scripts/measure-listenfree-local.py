"""Windows-only local playback benchmark (Python 3.11+, psutil).

Run one clean, private desktop per sample. This exercises the actual Windows
renderer and shared audio endpoint with silent PCM. It cannot measure physical
display cadence, focus or compositor latency on the interactive desktop.
Use a portable bundle to include its independent playback core. A standalone
GUI executable without its sibling core exercises the in-process path.
"""
import argparse
from contextlib import contextmanager, closing
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import sqlite3
import struct
import subprocess
import tempfile
import time
import uuid
import wave
import zlib

import psutil


class Startup(c.Structure):
    _fields_ = [
        ("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR),
        ("title", w.LPWSTR), ("geometry", w.DWORD * 7), ("flags", w.DWORD),
        ("show", w.WORD), ("reserved_size", w.WORD), ("reserved_data", w.LPVOID),
        ("stdin", w.HANDLE), ("stdout", w.HANDLE), ("stderr", w.HANDLE),
    ]


class ProcessInfo(c.Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE),
                ("pid", w.DWORD), ("tid", w.DWORD)]


def core_command(exe, op):
    core = exe.with_name("listenfree-core.exe")
    profile = exe.parent / "ListenFreeNextPreview-data" / "core"
    reply = subprocess.run(
        [str(core), "request", str(profile)], input=json.dumps({"action": {"op": op}}),
        text=True, capture_output=True, check=True, timeout=10, creationflags=subprocess.CREATE_NO_WINDOW,
    )
    result = json.loads(reply.stdout)
    if not result["accepted"]:
        raise RuntimeError(f"Test core rejected {op}")
    return result.get("snapshot")


def fixture_cores(exe):
    expected = exe.with_name("listenfree-core.exe")
    matches = []
    for proc in psutil.process_iter(["name"]):
        if (proc.info["name"] or "").lower() != "listenfree-core.exe":
            continue
        try:
            if Path(proc.exe()) == expected:
                matches.append(proc)
        except (psutil.NoSuchProcess, psutil.AccessDenied):
            continue
    return matches


@contextmanager
def isolated_player(exe, args, offscreen):
    if any((p.info["name"] or "").lower() in {"listenfreenext.exe", "meliora.exe"}
           for p in psutil.process_iter(["name"])):
        raise RuntimeError("Next already running, skipping isolated run")
    user = c.WinDLL("user32", use_last_error=True)
    kernel = c.WinDLL("kernel32", use_last_error=True)
    user.CreateDesktopW.restype = w.HANDLE
    user.CreateDesktopW.argtypes = [w.LPCWSTR, w.LPCWSTR, w.LPVOID, w.DWORD, w.DWORD, w.LPVOID]
    user.CloseDesktop.argtypes = [w.HANDLE]
    kernel.CreateProcessW.argtypes = [
        w.LPCWSTR, w.LPWSTR, w.LPVOID, w.LPVOID, w.BOOL, w.DWORD, w.LPVOID,
        w.LPCWSTR, c.POINTER(Startup), c.POINTER(ProcessInfo),
    ]
    kernel.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
    kernel.CloseHandle.argtypes = [w.HANDLE]
    kernel.TerminateProcess.argtypes = [w.HANDLE, w.UINT]
    name = "LFBench_" + uuid.uuid4().hex
    desktop = user.CreateDesktopW(name, None, None, 0, 0x00CF, None)
    if not desktop:
        raise c.WinError(c.get_last_error())
    info = ProcessInfo()
    try:
        startup = Startup(cb=c.sizeof(Startup), desktop=name)
        command = c.create_unicode_buffer(subprocess.list2cmdline([str(exe), *args]))
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("MELIORA_", "LISTENFREE_", "GPUI_", "DEVICE_PROVIDER"))}
        env["MELIORA_LOG"] = "info,symphonia=warn"
        if offscreen:
            env["GPUI_FORCE_OFFSCREEN"] = "1"
        block = c.create_unicode_buffer("\0".join(f"{k}={env[k]}" for k in sorted(env)) + "\0")
        if not kernel.CreateProcessW(str(exe), command, None, None, False, 0x400,
                                     block, str(exe.parent), c.byref(startup), c.byref(info)):
            raise c.WinError(c.get_last_error())
        kernel.CloseHandle(info.thread)
        yield psutil.Process(info.pid), desktop
    finally:
        if info.process:
            if kernel.WaitForSingleObject(info.process, 0) == 258:
                kernel.TerminateProcess(info.process, 0)
                kernel.WaitForSingleObject(info.process, 5000)
            kernel.CloseHandle(info.process)
        user.CloseDesktop(desktop)
        # The portable core deliberately survives GUI exit. Only ever target
        # the core copied into this new, random benchmark directory.
        cores = fixture_cores(exe)
        if cores:
            try:
                core_command(exe, "shutdown")
            except (subprocess.SubprocessError, ValueError, RuntimeError):
                pass
            _, alive = psutil.wait_procs(cores, timeout=3)
            for core in alive:
                if core.is_running() and Path(core.exe()) == exe.with_name("listenfree-core.exe"):
                    core.terminate()
                    core.wait(timeout=5)


def verify_window(desktop, pid):
    """Only count windows owned by the test process on its private desktop."""
    user = c.WinDLL("user32", use_last_error=True)
    user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
    user.IsWindowVisible.argtypes = [w.HWND]
    user.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
    enum = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    user.EnumDesktopWindows.argtypes = [w.HANDLE, enum, w.LPARAM]
    sizes = []
    clients = []

    @enum
    def collect(hwnd, _):
        owner = w.DWORD()
        user.GetWindowThreadProcessId(hwnd, c.byref(owner))
        if owner.value == pid and user.IsWindowVisible(hwnd):
            rect = w.RECT()
            if user.GetClientRect(hwnd, c.byref(rect)):
                sizes.append((rect.right, rect.bottom))
                if rect.right >= 700 and rect.bottom >= 500:
                    clients.append(hwnd)
        return True

    if not user.EnumDesktopWindows(desktop, collect, 0):
        raise c.WinError(c.get_last_error())
    if len(clients) != 1:
        raise RuntimeError(f"Expected one main window on private desktop, clients={sizes}")
    print(f"Private desktop client sizes: {sizes}", flush=True)
    return clients[0]


def check_resize(desktop, proc, log, offscreen):
    """Stress back-buffer view release and reconstruction after timing ends."""
    user = c.WinDLL("user32", use_last_error=True)
    user.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
    user.GetWindowRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
    user.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
    # Never move, reorder or activate the private test window.
    flags = 0x0002 | 0x0004 | 0x0010 | 0x4000
    for width, height in [(1348, 924), (2032, 1270), (1451, 961), (1680, 1080)]:
        hwnd = verify_window(desktop, proc.pid)
        outer, client = w.RECT(), w.RECT()
        if not user.GetWindowRect(hwnd, c.byref(outer)) or not user.GetClientRect(hwnd, c.byref(client)):
            raise c.WinError(c.get_last_error())
        # SetWindowPos sizes the outer frame. DXGI sizes the client.
        dw = outer.right - outer.left - client.right
        dh = outer.bottom - outer.top - client.bottom
        offset = log.stat().st_size
        if not proc.is_running() or not user.SetWindowPos(hwnd, None, 0, 0, width + dw, height + dh, flags):
            raise c.WinError(c.get_last_error())
        expected = f"[dx] targets {width}x{height} shader_input={str(not offscreen).lower()}"
        deadline = time.monotonic() + 5
        lines = []
        while time.monotonic() < deadline and proc.is_running():
            time.sleep(.15)
            with log.open("rb") as stream:
                stream.seek(offset)
                lines = stream.read().decode("utf8", errors="replace").splitlines()
            if any(expected in line and "glass=true" in line for line in lines):
                break
        else:
            if proc.is_running():
                verify_window(desktop, proc.pid)
            print("Resize diagnostics", [line for line in lines if "[dx]" in line or "ERROR" in line][-8:])
            raise RuntimeError(f"Failed to render the resized surface: {expected}")
    print("Resize and redraw checks passed", flush=True)


def write_tracks(music, duration, with_art):
    def png_chunk(kind, payload):
        return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", zlib.crc32(kind + payload))

    def riff_chunk(kind, payload):
        return kind + struct.pack("<I", len(payload)) + payload + bytes(len(payload) % 2)

    sample = None
    for i in range(1, 25):
        folder = music / f"album-{i:02d}" if with_art else music
        folder.mkdir(exist_ok=True)
        track = folder / f"{i:02d}.wav"
        if i == 1:
            sample = track
        with wave.open(str(track), "wb") as stream:
            stream.setparams((2, 2, 48000, 0, "NONE", "not compressed"))
            for _ in range(duration if i == 1 else 1):
                stream.writeframesraw(bytes(48000 * 4))
        if with_art:
            # Distinct synthetic covers and RIFF metadata exercise the scanner,
            # thumbnail, artwork, album projection and texture upload paths.
            side = 1024
            row = b"\0" + bytes((i * 10, 72, 255 - i * 9)) * side
            (folder / "cover.png").write_bytes(
                b"\x89PNG\r\n\x1a\n"
                + png_chunk(b"IHDR", struct.pack(">IIBBBBB", side, side, 8, 2, 0, 0, 0))
                + png_chunk(b"IDAT", zlib.compress(row * side))
                + png_chunk(b"IEND", b""))
            tags = b"INFO" + riff_chunk(b"IPRD", f"Album {i:02d}\0".encode())
            tags += riff_chunk(b"IART", b"Benchmark\0") + riff_chunk(b"INAM", f"Silent {i:02d}\0".encode())
            with track.open("r+b") as f:
                f.seek(0, 2)
                f.write(riff_chunk(b"LIST", tags))
                size = f.tell()
                f.seek(4)
                f.write(struct.pack("<I", size - 8))
    return sample


def install_fixture(root, binary, seed=None):
    root.mkdir()
    exe = root / "ListenFreeNext.exe"
    shutil.copyfile(binary, exe)
    for helper in ("listenfree-core.exe", "listenfree-sourcehost.exe"):
        if (binary.parent / helper).is_file():
            shutil.copyfile(binary.parent / helper, root / helper)
    (root / "ListenFreeNext.portable").write_bytes(b"ListenFree Next Preview portable v1\n")
    profile = root / "ListenFreeNextPreview-data"
    profile.mkdir()
    (profile / ".listenfree-next-preview-profile").write_bytes(b"ListenFree Next Preview profile v1\n")
    data = profile / "data"
    if seed:
        # Only copy our own isolated snapshot, including any SQLite sidecars.
        shutil.copytree(seed, data)
    else:
        data.mkdir()
    return exe, data


def configure(data, music, options):
    settings = {"scanning": {"paths": [str(music)]},
                "interface": {"startup_library_view": options.page}}
    (data / "settings.json").write_text(json.dumps(settings), encoding="utf8")
    state = {"volume": 0.0, "show_queue": options.queue, "window_information": {
        "maximized": not options.windowed, "size": {"width": 1120, "height": 720}}}
    (data / "app_data.json").write_text(json.dumps(state), encoding="utf8")


def report_residency(proc):
    """Outside the timing window, count private resident pages, not reservations.

    Only inspect the address map of the fixture we launched. Do not read page
    contents, emit addresses or infer owners from region sizes.
    """
    class Region(c.Structure):
        _fields_ = [
            ("start", c.c_size_t), ("base", c.c_size_t), ("protection", w.DWORD),
            ("partition", w.WORD), ("size", c.c_size_t), ("state", w.DWORD),
            ("access", w.DWORD), ("kind", w.DWORD),
        ]

    kernel = c.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
    kernel.OpenProcess.restype = w.HANDLE
    kernel.CloseHandle.argtypes = [w.HANDLE]
    kernel.VirtualQueryEx.argtypes = [w.HANDLE, c.c_size_t, w.LPVOID, c.c_size_t]
    kernel.VirtualQueryEx.restype = c.c_size_t
    kernel.K32QueryWorkingSetEx.argtypes = [w.HANDLE, w.LPVOID, w.DWORD]
    # PROCESS_QUERY_INFORMATION. Neither changing the WS nor reading memory
    # with ReadProcessMemory is required.
    if not proc.is_running() or c.sizeof(w.HANDLE) != 8:
        raise RuntimeError("Residency reporting requires live x64 benchmark processes")
    handle = kernel.OpenProcess(0x400, False, proc.pid)
    if not handle:
        raise c.WinError(c.get_last_error())
    by_kind = {0x20000: 0, 0x40000: 0, 0x1000000: 0}
    allocations = {}
    cursor, region = 0, Region()
    page_size = 4096  # Windows x64 base pages
    try:
        while kernel.VirtualQueryEx(handle, cursor, c.byref(region), c.sizeof(region)):
            cursor = region.start + region.size
            if region.state == 0x10000:  # MEM_FREE
                continue
            stats = allocations.setdefault(region.base, [0, 0, 0])
            stats[0] += region.size
            if region.state != 0x1000:  # MEM_COMMIT
                continue
            stats[1] += region.size
            if region.access & 0x101:  # Guard and no-access pages
                continue
            for start in range(region.start, cursor, 4096 * page_size):
                n = min(4096, (cursor - start) // page_size)
                # PSAPI_WORKING_SET_EX_INFORMATION is a pointer and a flags word.
                buf = (c.c_size_t * (n * 2))()
                buf[::2] = range(start, start + n * page_size, page_size)
                if not kernel.K32QueryWorkingSetEx(handle, buf, c.sizeof(buf)):
                    raise c.WinError(c.get_last_error())
                # Valid (bit 0) and not shared (bit 15), including modified
                # image pages that VirtualQueryEx still classifies as MEM_IMAGE.
                private = sum((flags & 0x8001) == 1 for flags in buf[1::2]) * page_size
                stats[2] += private
                by_kind[region.kind] += private
        if c.get_last_error() != 87:  # ERROR_INVALID_PARAMETER past the last region
            raise c.WinError(c.get_last_error())
    finally:
        kernel.CloseHandle(handle)
    mib = lambda value: round(value / 2**20, 3)
    print("GUI private resident MiB", dict(zip(
        ("MEM_PRIVATE", "MEM_MAPPED", "MEM_IMAGE"), map(mib, by_kind.values()))),
        "total", mib(sum(by_kind.values())), "psutil", mib(proc.memory_full_info().uss))
    print("Top GUI allocations, span / committed / private resident MiB",
          [tuple(map(mib, stats)) for stats in
           sorted(allocations.values(), key=lambda row: -row[2])[:12]])


def report_gpu(pid):
    # A one-time WDDM snapshot outside the CPU measurement interval. Adapter
    # usage may overlap residency. Never add GPU usage to the process tree.
    command = (
        "$ErrorActionPreference='Stop';"
        f"$rows=@(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory "
        f"| Where-Object {{$_.Name.StartsWith('pid_{int(pid)}_')}} "
        "| Select-Object DedicatedUsage,SharedUsage,TotalCommitted);"
        "ConvertTo-Json -Compress -InputObject $rows"
    )
    try:
        result = subprocess.run(
            ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", command],
            capture_output=True, check=True, timeout=12, creationflags=subprocess.CREATE_NO_WINDOW,
        )
        rows = json.loads(result.stdout)
        if rows:
            print("GPU snapshot MiB", {k: round(sum(row[k] for row in rows) / 2**20, 3)
                                       for k in rows[0]})
            return
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    print("GPU snapshot unavailable")


def measure_one(exe, data, sample, options, output, sampler):
    log = data.parent / "logs" / "meliora.log"
    args = [] if options.idle else [str(sample)]
    with isolated_player(exe, args, options.offscreen) as (proc, desktop):
        print(f"pid={proc.pid}, {options.page}, windowed={options.windowed}, idle={options.idle}, "
              f"queue={options.queue}, artwork={options.art}",
              flush=True)
        deadline = time.monotonic() + options.warmup
        while time.monotonic() < deadline and proc.is_running():
            time.sleep(.2)
        text = log.read_text(encoding="utf8", errors="replace") if log.exists() else ""
        if not proc.is_running() or "[startup] first frame" not in text:
            raise RuntimeError("No first frame in isolated run\n" + text[-1200:])
        with closing(sqlite3.connect((data / "library.db").as_uri() + "?mode=ro", uri=True)) as db:
            count, = db.execute("SELECT count(*) FROM track").fetchone()
            albums, = db.execute("SELECT count(DISTINCT album_id) FROM track").fetchone()
            print(f"{count} tracks, {albums} albums", flush=True)
        cores = fixture_cores(exe)
        position = None
        if exe.with_name("listenfree-core.exe").exists():
            if len(cores) != 1 or "independent local playback core connected" not in text:
                raise RuntimeError("Portable GUI did not attach to one isolated core")
            snapshot = core_command(exe, "snapshot")
            print("Isolated core", cores[0].pid, snapshot["state"], snapshot["position_ms"], flush=True)
            if not options.idle:
                if snapshot["state"] != "Playing" or snapshot["position_ms"] < 1:
                    raise RuntimeError("Expected active playback from portable core")
                position = snapshot["position_ms"]
        elif not options.idle and ("Opened device:" not in text or "media prepared for playback" not in text):
            raise RuntimeError("In-process playback did not open the device")
        if count != 24 or (options.art and albums != 24):
            raise RuntimeError(f"Unexpected scan/output ({count} rows)\n" + text[-1200:])
        verify_window(desktop, proc.pid)
        roots = [proc, *cores]
        sampler["measure"](roots, output, options.seconds, 1)
        rows, races = sampler["collect"](roots)
        if races or not all(root in rows for root in roots):
            raise RuntimeError("Benchmark process tree changed during final sample")
        print("Final private WS MiB", [
            (child.name(), round(values[0] / 2**20, 3)) for child, values in rows.items()
        ])
        if options.residency:
            report_residency(proc)
        if options.gpu:
            report_gpu(proc.pid)
        if options.resize_check:
            check_resize(desktop, proc, log, options.offscreen)
        if position is not None:
            after = core_command(exe, "snapshot")
            print("Isolated core end", after["state"], after["position_ms"])
            if after["state"] != "Playing" or after["position_ms"] <= position:
                raise RuntimeError("Portable core playback did not advance")
        text = log.read_text(encoding="utf8", errors="replace")
        for line in text.splitlines():
            if any(k in line for k in ("[mem] periodic", "[frame] periodic", "[frame] render tally",
                                      "Using GPU:", "[startup] first frame", "[dx] targets")):
                print(line)
        if not options.idle and "Playback queue ended" in text:
            raise RuntimeError("Playback ended during measurement")
        errors = [line for line in text.splitlines()
                  if " ERROR " in line and "cursor position" not in line]
        if not proc.is_running() or errors:
            raise RuntimeError("Application error in isolated run\n" + "\n".join(errors)[-1200:])


def run(options):
    c.windll.user32.SetProcessDpiAwarenessContext(c.c_void_p(-4))
    sampler = runpy.run_path(str(Path(__file__).with_name("measure-windows-tree.py")))
    versions = [("candidate", options.binary)]
    if options.reference:
        versions.insert(0, ("reference", options.reference))
    for label, binary in versions:
        with binary.open("rb") as stream:
            print(label, hashlib.file_digest(stream, "sha256").hexdigest(), flush=True)

    with tempfile.TemporaryDirectory(prefix="lf-bench-") as tmp:
        root = Path(tmp).resolve()
        music = root / "silent"
        music.mkdir()
        # Fix the progress-bar velocity across short runs and the 30+62s run.
        duration = max(122, options.warmup + options.seconds + 30)
        sample = write_tracks(music, duration, options.art)
        seed = None
        if options.warm_library:
            exe, seed = install_fixture(root / "seed", versions[0][1])
            configure(seed, music, options)
            with isolated_player(exe, [], False) as (proc, desktop):
                time.sleep(7)
                verify_window(desktop, proc.pid)
                with closing(sqlite3.connect((seed / "library.db").as_uri() + "?mode=ro", uri=True)) as db:
                    if db.execute("SELECT count(*) FROM track").fetchone() != (24,):
                        raise RuntimeError("Fixture scan incomplete")
            print("Reusing a single scanned database for all samples", flush=True)
        for index in range(1, options.rounds + 1):
            for label, binary in versions:
                name = f"{index}-{label}"
                output = options.output
                if options.reference or options.rounds > 1:
                    output = output.with_name(f"{output.stem}-{name}.csv")
                if output.exists():
                    raise FileExistsError(output)
                print("Measuring", name, flush=True)
                with tempfile.TemporaryDirectory(dir=root, prefix=name) as trial:
                    exe, data = install_fixture(Path(trial) / "bundle", binary, seed)
                    configure(data, music, options)
                    measure_one(exe, data, sample, options, output, sampler)
            versions.reverse()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--reference", type=Path, help="Second binary for alternating A/B trials")
    parser.add_argument("--rounds", type=int, default=1)
    parser.add_argument("--warm-library", action="store_true", help="Clone a pre-scanned library")
    parser.add_argument("--gpu", action="store_true", help="Query WDDM after each interval")
    parser.add_argument("--residency", action="store_true",
                        help="Cross-check x64 GUI private residency page by page after each interval")
    parser.add_argument("--page", choices=("albums", "tracks"), default="albums")
    parser.add_argument("--warmup", type=int, default=30)
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--idle", action="store_true")
    parser.add_argument("--queue", action="store_true")
    parser.add_argument("--art", action="store_true")
    parser.add_argument("--windowed", action="store_true")
    parser.add_argument("--resize-check", action="store_true",
                        help="Exercise four D3D11 surface rebuilds after measuring the windowed candidate")
    parser.add_argument("--offscreen", action="store_true",
                        help="Force the D3D11 compatibility path for comparison")
    opts = parser.parse_args()
    if opts.resize_check and (not opts.windowed or opts.reference):
        parser.error("--resize-check requires --windowed and a single candidate")
    if os.name != "nt" or opts.rounds < 1 or opts.seconds < 1 or opts.warmup < 1 or opts.output.exists():
        parser.error("Requires Windows, a fresh output file and positive durations.")
    run(opts)
