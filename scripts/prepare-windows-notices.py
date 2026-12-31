"""Prepare notices for the exact Windows builds, without local absolute paths."""
import argparse
import hashlib
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "rust" / "listenfree"
HOST = ROOT / "rust" / "sourcehost"
selected_files = runpy.run_path(str(Path(__file__).with_name("collect-meliora-notices.py")))["selected_files"]


def dependencies(workspace):
    options = ["--no-default-features", "--features", "online_sources"] if workspace == APP else []
    command = ["cargo", "+1.100.1-x86_64-pc-windows-msvc", "metadata", "--locked", "--offline",
               "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc", *options]
    graph = json.loads(subprocess.check_output(command, cwd=workspace))
    nodes = {item["id"]: item for item in graph["resolve"]["nodes"]}
    roots = {graph["resolve"]["root"]}
    if workspace == APP:
        roots.update(p["id"] for p in graph["packages"] if p["name"] == "meliora-playback")
    seen = set()
    while roots:
        key = roots.pop()
        if key in seen:
            continue
        seen.add(key)
        for dep in nodes[key]["deps"]:
            if any(k["kind"] != "dev" for k in dep["dep_kinds"]):
                roots.add(dep["pkg"])
    return [p for p in graph["packages"] if p["id"] in seen]


def fdk_source(package, dest):
    # This Windows MSVC build uses the original Cargo archive, with no GNU patch.
    entry = next(p for p in tomllib.loads((APP / "Cargo.lock").read_text(encoding="utf8"))["package"]
                 if p["name"] == package["name"] and p["version"] == package["version"])
    source = Path(package["manifest_path"]).parent
    cache = source.parents[2] / "cache" / source.parent.name / (source.name + ".crate")
    if hashlib.sha256(cache.read_bytes()).hexdigest() != entry["checksum"]:
        raise ValueError("FDK source archive differs from Cargo.lock")
    with tarfile.open(cache, "r:gz") as archive:
        for item in archive:
            if item.isfile():
                path = source / Path(item.name).relative_to(source.name)
                if not path.resolve().is_relative_to(source.resolve()) or path.read_bytes() != archive.extractfile(item).read():
                    raise ValueError("Local FDK source differs from the published archive")
    shutil.copyfile(cache, dest / (source.name + ".tar.gz"))
    shutil.copyfile(source / "aac" / "NOTICE", dest / "FDK-AAC-NOTICE.txt")


def prepare(dest):
    dest.mkdir(parents=True, exist_ok=False)
    entries = {}
    texts = {}
    for workspace in (APP, HOST):
        for package in dependencies(workspace):
            key = (package["name"], package["version"], package["source"] or "workspace")
            if key in entries:
                continue
            if package["name"] == "fdk-aac-sys":
                fdk_source(package, dest)
            files = {}
            for name, path in sorted(selected_files(package, workspace).items()):
                data = path.read_bytes()
                digest = hashlib.sha256(data).hexdigest()
                files[name] = digest
                texts[digest] = data
            entries[key] = (package.get("license") or "see included notices", files)
    with (dest / "Rust-dependencies.txt").open("x", encoding="utf8") as output:
        output.write("ListenFree Next | Windows x64 MSVC | application, playback core, source host and build dependencies\n")
        output.write("Cargo license expressions and bundled notices. Source versions are pinned in the two Cargo.lock files.\n")
        for (name, version, origin), (license_id, files) in sorted(entries.items()):
            output.write(f"\n{name} {version} | {license_id} | {origin}\n")
            for path, digest in files.items():
                output.write(f"  {path} | {digest}\n")
    with (dest / "Rust-license-texts.txt").open("xb") as output:
        for digest, data in sorted(texts.items()):
            output.write(f"\n\n----- SHA256 {digest} -----\n".encode())
            output.write(data)
    if not (dest / "FDK-AAC-NOTICE.txt").is_file():
        raise ValueError("FDK source companion missing")
    print(f"Included {len(entries)} packages and {len(texts)} distinct notice files")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("destination", type=Path)
    prepare(parser.parse_args().destination)
