#!/usr/bin/env python3
"""Collect actual third-party notice files for the pinned preview source.
The output is an audit input, NOT clearance to distribute an executable.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

WINDOWS = "x86_64-pc-windows-gnu"
UPSTREAM = "d536f5d405ef69b8b800bfb32e76700fbb10d9e4"
LOCK_SHA256 = "5b45a52920c0914a9efa499e08cb29cf9957168650da5efd8d9807502f5711d2"
NOTICE = re.compile(r"^(?:licen[cs]e|copying|notice|copyright|third[-_ ]?party|unlicense|ofl)(?:$|[._ -])", re.I)


def run(cmd, cwd):
    return subprocess.check_output(cmd, cwd=cwd, text=True)


def dependency_graph(source, target):
    m = json.loads(run(["cargo", "metadata", "--offline", "--locked",
                        "--no-default-features", "--format-version", "1",
                        "--filter-platform", target], source))
    p = {x["id"]: x for x in m["packages"]}
    nodes = {x["id"]: x for x in m["resolve"]["nodes"]}
    root = m["resolve"]["root"]
    if root is None or p[root]["name"] != "meliora":
        raise RuntimeError("Run against the pinned Meliora workspace root")
    seen = set()
    todo = [root]
    while todo:
        current = todo.pop()
        if current in seen:
            continue
        seen.add(current)
        for d in nodes[current]["deps"]:
            # Exclude only dev edges. The host graph is collected separately
            # because Cargo build scripts/proc macros may use host crates.
            if any(k["kind"] in (None, "build") for k in d["dep_kinds"]):
                todo.append(d["pkg"])
    return {key: p[key] for key in seen}


def source_root(manifest, package, workspace):
    path = manifest.parent.resolve()
    origin = package["source"]
    if origin is None:
        if not path.is_relative_to(workspace):
            raise RuntimeError(f"Unexpected local dependency {package['name']}")
        return workspace
    if origin.startswith("registry+"):
        return path
    if origin.startswith("git+"):
        root = Path(run(["git", "rev-parse", "--show-toplevel"], path).strip()).resolve()
        if not path.is_relative_to(root):
            raise RuntimeError("Unexpected Git dependency root")
        return root
    raise RuntimeError(f"Unrecognized package source: {origin}")


def candidates(folder):
    """Root-level declared notice terms plus simple LICENSES/NOTICES trees."""
    out = []
    for p in folder.iterdir():
        if p.is_file() and NOTICE.match(p.name):
            out.append(p)
        elif p.is_dir() and p.name.lower() in ("licenses", "licences", "notices"):
            out.extend(f for f in p.rglob("*") if f.is_file())
    return out


def selected_files(package, workspace):
    manifest = Path(package["manifest_path"]).resolve()
    root = source_root(manifest, package, workspace)
    here = manifest.parent
    files = []
    # A workspace/git crate may inherit a license at an ancestor.
    for folder in (here, *here.parents):
        if not folder.is_relative_to(root):
            break
        files.extend(candidates(folder))
        if folder == root:
            break
    declared = package.get("license_file")
    if declared:
        files.append(here / declared)
    if package["name"] == "fdk-aac-sys":
        files.append(here / "aac" / "NOTICE")
    if package["name"] == "meliora":
        files += [workspace / "assets/icons/LICENSE",
                  workspace / "assets/icons/LICENSE-meliora-icons"]
    result = {}
    for path in files:
        actual = path.resolve()
        # Do not follow links outside the specific source provenance.
        if not actual.is_relative_to(root) or not actual.is_file():
            raise RuntimeError(f"Missing/out-of-source notice for {package['name']}: {path.name}")
        result[actual.relative_to(root).as_posix()] = actual
    return result


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("source", type=Path, help="prepared pinned Meliora source root")
    ap.add_argument("destination", type=Path, help="new empty output directory")
    ap.add_argument("--target", default=WINDOWS)
    args = ap.parse_args()
    source = args.source.resolve()
    if not (source / "Cargo.lock").is_file():
        ap.error("source must contain Cargo.lock")
    if run(["git", "rev-parse", "HEAD"], source).strip() != UPSTREAM:
        ap.error("source is not the pinned Meliora commit")
    lock_sha = hashlib.sha256((source / "Cargo.lock").read_bytes()).hexdigest()
    if lock_sha != LOCK_SHA256:
        ap.error("Cargo.lock changed; review and update the audit pin first")
    dest = args.destination.resolve()
    if dest.is_relative_to(source):
        ap.error("destination must be outside the prepared source")
    rustc = run(["rustc", "-vV"], source).splitlines()
    host = next(line.split(": ", 1)[1] for line in rustc if line.startswith("host: "))
    graphs = {t: dependency_graph(source, t) for t in sorted({host, args.target})}
    packages = {}
    for target, graph in graphs.items():
        for key, package in graph.items():
            packages.setdefault(key, (package, set()))[1].add(target)
    dest.mkdir()  # Never overwrite previous evidence.
    records = []
    for _, (package, platforms) in sorted(packages.items(), key=lambda pair: (
            pair[1][0]["name"], pair[1][0]["version"], pair[1][0]["source"] or "")):
        origin = package["source"] or "prepared-workspace"
        # No local paths or runtime/user data in the manifest.
        pid = f'{package["name"]}-{package["version"]}-' + hashlib.sha256(origin.encode()).hexdigest()[:10]
        files = selected_files(package, source)
        copied = []
        for rel, path in sorted(files.items()):
            data = path.read_bytes()
            output = dest / "notices" / pid / rel
            output.parent.mkdir(parents=True, exist_ok=True)
            with output.open("xb") as out:
                out.write(data)
            copied.append({"path": rel, "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)})
        records.append({"id": pid, "name": package["name"], "version": package["version"],
                        "source": origin, "license": package["license"],
                        "platforms": sorted(platforms), "notice_files": copied})
    result = {"target": args.target, "host": host, "rustc": rustc[0],
              "upstream": UPSTREAM, "lock_sha256": lock_sha,
              "graphs": {t: len(g) for t, g in graphs.items()}, "packages": records,
              "scope": "non-dev dependency graph union for host and target; conservative audit input only"}
    with (dest / "manifest.json").open("x", encoding="utf-8") as out:
        json.dump(result, out, indent=2, ensure_ascii=False)
        out.write("\n")
    missing = [r["id"] for r in records if not r["notice_files"]]
    empty_license = [r["id"] for r in records if not r["license"]]
    print(f"{len(records)} packages; {sum(len(r['notice_files']) for r in records)} files; "
          f"{len(missing)} without discovered notice text; {len(empty_license)} without declared license")
    print("Missing text:", ", ".join(missing))
    print("Missing declared license:", ", ".join(empty_license))


if __name__ == "__main__":
    main()
