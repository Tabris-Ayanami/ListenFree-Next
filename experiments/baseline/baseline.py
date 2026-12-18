"""ListenFree Next baseline data validation and deterministic test inputs."""
import argparse
import hashlib
import json
import math
import pathlib
import struct
import sys
import wave

MIB = 1024 * 1024
CONDITIONS = ("machine", "display_mode", "adapter", "power_mode", "dpi",
              "fixture_sha256", "scenario", "audio_endpoint")
METRICS = {
    "cpu_cores": "cores",
    "private_working_set_bytes": "MiB",
    "private_bytes": "MiB",
}
MIN_SECONDS = 60
MIN_RUNS = 5


def percentile(values, q):
    """Nearest rank; do not interpolate or hide sample count."""
    if not values:
        return None
    return sorted(values)[max(0, math.ceil(q * len(values)) - 1)]


def summarize(run):
    if run.get("schema") != 1 or run.get("evidence") not in {"synthetic", "windows"}:
        raise ValueError("schema=1 and evidence=synthetic|windows required")
    for k in ("build", "exe_sha256", *CONDITIONS):
        if not isinstance(run.get(k), str) or not run[k].strip():
            raise ValueError(f"Missing run metadata: {k}")
    for k in ("exe_sha256", "fixture_sha256"):
        if len(run[k]) != 64 or any(c not in "0123456789abcdef" for c in run[k]):
            raise ValueError(f"Invalid SHA-256: {k}")
    samples = run["samples"]
    if len(samples) < 2:
        raise ValueError("At least two timed samples required")
    if not all(type(s.get("t_s")) in (int, float) and math.isfinite(s["t_s"]) for s in samples):
        raise ValueError("Invalid timestamp")
    times = [s["t_s"] for s in samples]
    if times[0] < 0 or any(a >= b for a, b in zip(times, times[1:])):
        raise ValueError("Timestamps must be strictly increasing and nonnegative")
    metrics = {}
    for field, unit in METRICS.items():
        values = []
        for s in samples:
            val = s.get(field)
            if val is None:
                continue
            if type(val) not in (int, float) or not math.isfinite(val) or val < 0:
                raise ValueError(f"Invalid metric: {field}")
            values.append(val / MIB if unit == "MiB" else val)
        metrics[field] = {
            "unit": unit, "samples": len(values), "expected_samples": len(samples),
            "status": "not_measured" if not values else "partial" if len(values) < len(samples) else "measured",
            "p50": percentile(values, .50), "p95": percentile(values, .95),
            "p99": percentile(values, .99) if len(values) >= 100 else None,
            "peak": max(values, default=None),
        }
    duration = times[-1] - times[0]
    return {"build": run["build"], "exe_sha256": run["exe_sha256"], "duration_s": duration,
            "max_sample_gap_s": max(b - a for a, b in zip(times, times[1:])),
            "evidence": run["evidence"], "exploratory": run["evidence"] != "windows" or duration < MIN_SECONDS,
            "metrics": metrics, "not_measured_here": ["frame_timing", "gpu_time", "energy", "audio_loopback"]}


def suite(groups):
    runs = [run for group in groups for run in group]
    out = []
    for group in groups:
        if not group:
            raise ValueError("No runs in group")
        data = [summarize(r) for r in group]
        identity = {(r["build"], r["exe_sha256"]) for r in group}
        if len(identity) != 1:
            raise ValueError("A build group must identify one exact executable")
        out.append({"build": data[0]["build"], "runs": data,
                    "exploratory": len(group) < MIN_RUNS or any(r["exploratory"] for r in data)})
    differences = [k for k in ("evidence", *CONDITIONS)
                   if any(r[k] != runs[0][k] for r in runs[1:])]
    return {"schema": 1, "matched_conditions": not differences,
            "unmatched_conditions": differences, "groups": out,
            "note": "Matched reported metadata does not establish validity or a winner. Confirm workload, counter coverage and run order."}


def manifest(folder, seconds):
    folder.mkdir(parents=True, exist_ok=True)
    f = folder / "tone-marker-48k-mono.wav"
    # Integer arithmetic for reproducibility across platforms. Exact 1 s periodic pattern, ±4000.
    block = b"".join(struct.pack("<h", 4000 - 160 * abs((i % 100) - 50)) for i in range(48000))
    with wave.open(str(f), "wb") as w:
        w.setparams((1, 2, 48000, 0, "NONE", "not compressed"))
        for _ in range(seconds):
            w.writeframesraw(block)
    tracks = folder / "tracks.jsonl"
    with tracks.open("w", encoding="utf-8", newline="\n") as out:
        for i in range(10000):
            out.write(json.dumps({"id": f"synthetic:{i:05}", "title": f"合成曲目 {i:05} · Synthetic long title",
                                  "artist": f"Test artist {i % 71}", "album": f"测试专辑 {i // 20:03}"},
                                 ensure_ascii=False, sort_keys=True) + "\n")
    contents = {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in (f, tracks)}
    (folder / "manifest.json").write_text(json.dumps(contents, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return contents


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subs = parser.add_subparsers(dest="command", required=True)
    s = subs.add_parser("summarize")
    s.add_argument("--build", nargs="+", action="append", type=pathlib.Path, required=True,
                   help="Pass one flag per build, followed by that build's separate JSON trials.")
    s.add_argument("--out", type=pathlib.Path)
    f = subs.add_parser("make-fixtures")
    f.add_argument("directory", type=pathlib.Path)
    f.add_argument("--seconds", type=int, default=120)
    a = parser.parse_args()
    try:
        if a.command == "summarize":
            data = suite([[json.loads(p.read_text(encoding="utf-8-sig")) for p in group] for group in a.build])
        elif 1 <= a.seconds <= 900:
            data = manifest(a.directory, a.seconds)
        else:
            raise ValueError("Fixture duration must be 1–900 s")
        result = json.dumps(data, ensure_ascii=False, indent=2, allow_nan=False) + "\n"
        if getattr(a, "out", None):
            a.out.write_text(result, encoding="utf-8")
        else:
            sys.stdout.write(result)
    except (OSError, ValueError, KeyError, TypeError) as exc:
        parser.exit(2, f"{exc}\n")


if __name__ == "__main__":
    main()
