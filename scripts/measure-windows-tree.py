"""Sample Windows process trees without reading titles, paths, URLs or command lines.

Supply every independently started root (e.g. an already-running core and a
new UI). A discovered child stays in the cohort when its parent exits. This is
an interval sampler, not a replacement for an ETW trace of short-lived workers.
Requires psutil. Writes one CSV per run and refuses to overwrite an old run.
"""
import argparse
import csv
import math
import os
from pathlib import Path
import sys
import time

import psutil


def collect(tracked):
    # Process identity includes creation time. Never follow a reused PID.
    live = set()
    for root in tracked:
        if not root.is_running() or root in live:
            continue
        live.add(root)
        try:
            live.update(root.children(recursive=True))
        except psutil.NoSuchProcess:
            pass
    samples = {}
    races = 0
    for proc in live:
        try:
            with proc.oneshot():
                mem = proc.memory_full_info()
                cpu = proc.cpu_times()
            if not proc.is_running():
                races += 1
                continue
            samples[proc] = (mem.uss, mem.private, cpu.user + cpu.system)
        except psutil.NoSuchProcess:
            races += 1
    return samples, races


def percentile(values, fraction):
    return sorted(values)[math.ceil(fraction * len(values)) - 1]


def measure(roots, output, seconds, interval):
    tracked = set(roots)
    prior = {}
    previous_t = None
    start = deadline = time.perf_counter()
    series = {"private_ws_mib": [], "private_commit_mib": [], "cpu_ms_per_s": []}
    with output.open("x", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream)
        writer.writerow(["utc_ns", "elapsed_s", "sample_ms", "pids", "exit_races", *series])
        while deadline < start + seconds:
            time.sleep(max(0., deadline - time.perf_counter()))
            before = time.perf_counter()
            utc_ns = time.time_ns()
            rows, races = collect(tracked)
            end = time.perf_counter()
            if not rows:
                break
            tracked = set(rows)
            t = (before + end) / 2
            ws = sum(r[0] for r in rows.values()) / 2**20
            commit = sum(r[1] for r in rows.values()) / 2**20
            # 1000 ms/s = one saturated logical CPU. Omit partial intervals
            # instead of inventing CPU time for a process that came or went.
            rate = None
            if not races and rows.keys() == prior.keys():
                delta = sum(row[2] - prior[p][2] for p, row in rows.items())
                rate = round(delta * 1000 / (t - previous_t), 3)
            pids = " ".join(str(pid) for pid in sorted(p.pid for p in rows))
            values = (round(ws, 3), round(commit, 3), rate)
            writer.writerow([utc_ns, round(t - start, 6), round((end - before) * 1000, 3),
                             pids, races, *values])
            if not races:
                for data, value in zip(series.values(), values):
                    if value is not None:
                        data.append(value)
            prior = {} if races else rows
            previous_t = t
            deadline += interval
            if deadline < end:
                deadline += math.ceil((end - deadline) / interval) * interval
    if not series["private_ws_mib"]:
        raise RuntimeError("No complete samples captured")
    for key, data in series.items():
        if data:
            print(f"{key} n={len(data)} p50={percentile(data, .50)} "
                  f"p95={percentile(data, .95)} peak={max(data)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("pid", nargs="+", type=int)
    parser.add_argument("--seconds", type=float, default=120)
    parser.add_argument("--interval", type=float, default=1)
    args = parser.parse_args()
    if sys.platform != "win32" or os.getpid() in args.pid:
        parser.error("Select one or more Windows application PIDs")
    if not (0.1 <= args.interval <= args.seconds < math.inf):
        parser.error("Require finite duration >= interval >= 0.1 s")
    measure([psutil.Process(pid) for pid in args.pid], args.output, args.seconds, args.interval)
