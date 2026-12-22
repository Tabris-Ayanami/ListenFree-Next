#!/usr/bin/env python3
"""Create a verifiable local source companion, not a binary or a distribution approval."""
import gzip
import hashlib
import io
import json
import sys
import tarfile
from pathlib import Path, PurePosixPath

CRATE_SHA = "24516d2611506d5cb1833555adc75f6baf9fe2706b9c13e6fc33a6b22c51ca83"
HEADER_SHA = "e75f74edd8f03aee2a35986faa8c4ad7c0f18ac667559632c452a8586b3be8e6"
NOTICE_SHA = "95ec80da40b4af12ad4c4f3158c9cfb80f2479f3246e4260cb600827cc8c7836"
ROOT = "fdk-aac-sys-0.5.0"
HEADER = ROOT + "/aac/libFDK/include/common_fix.h"
NOTICE = ROOT + "/aac/NOTICE"
BLOCK = (
    b"#if !defined(_MSC_VER) && defined(__x86_64__)\n"
    b"FDK_INLINE SHORT fMax(SHORT a, SHORT b) { return fixmax_S(a, b); }\n"
    b"FDK_INLINE SHORT fMin(SHORT a, SHORT b) { return fixmin_S(a, b); }\n"
    b"#endif\n"
)
MODIFICATION = (
    "Third-Party Modified Version of the Fraunhofer FDK AAC Codec Library for Android.\n"
    "ListenFree Next developer-only GNU Windows compatibility change, 2026-12-21.\n"
    "Source companion prepared 2026-12-22.\n"
    "The two duplicate SHORT overloads guarded by !defined(_MSC_VER) && "
    "defined(__x86_64__) in aac/libFDK/include/common_fix.h were removed; "
    "the existing FIXP_SGL overloads remain. No decoder features were disabled.\n"
    "The complete original AAC license is retained without edits at aac/NOTICE. "
    "The original locked crate is supplied separately for provenance.\n"
    "This is a local developer artifact, not a patent license or a release clearance.\n"
).encode()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def main():
    if len(sys.argv) != 3:
        raise SystemExit("Usage: prepare-fdk-source-companion.py LOCKED_CRATE NEW_DIRECTORY")
    source = Path(sys.argv[1])
    out = Path(sys.argv[2])
    if out.exists() or out.is_symlink():
        raise SystemExit("Output exists; refusing overwrite.")
    raw = source.read_bytes()
    if sha(raw) != CRATE_SHA:
        raise SystemExit("Crate differs from pinned Cargo.lock checksum.")
    files = {}
    modes = {}
    with tarfile.open(fileobj=io.BytesIO(raw), mode="r:gz") as archive:
        for member in archive:
            path = PurePosixPath(member.name)
            if (
                path.is_absolute() or ".." in path.parts or not path.parts
                or path.parts[0] != ROOT or not member.isfile()
                or str(path) in files
            ):
                raise SystemExit(f"Unexpected crate entry: {member.name}")
            files[str(path)] = archive.extractfile(member).read()
            modes[str(path)] = member.mode & 0o777
    original = files.get(HEADER, b"")
    if sha(original) != HEADER_SHA or original.count(BLOCK) != 1:
        raise SystemExit("Unexpected FDK source header.")
    if sha(files.get(NOTICE, b"")) != NOTICE_SHA:
        raise SystemExit("Unexpected FDK NOTICE.")
    modified = original.replace(BLOCK, b"")
    files[HEADER] = modified
    notice_path = ROOT + "/LISTENFREE_FDK_MODIFICATION.txt"
    if notice_path in files:
        raise SystemExit("Unexpected modification notice in upstream crate.")
    files[notice_path] = MODIFICATION
    modes[notice_path] = 0o644

    out.mkdir()
    (out / "original-fdk-aac-sys-0.5.0.crate").write_bytes(raw)
    (out / "FDK-ORIGINAL-NOTICE.txt").write_bytes(files[NOTICE])
    (out / "FDK-MODIFICATION.txt").write_bytes(MODIFICATION)
    archive_path = out / "third-party-modified-fdk-aac-source.tar.gz"
    with archive_path.open("xb") as compressed:
        with gzip.GzipFile(filename="", fileobj=compressed, mode="wb", mtime=0) as gz:
            with tarfile.open(fileobj=gz, mode="w", format=tarfile.PAX_FORMAT) as archive:
                for name, data in sorted(files.items()):
                    member = tarfile.TarInfo(name)
                    member.size = len(data)
                    member.mode = modes[name]
                    member.mtime = 0
                    member.uid = member.gid = 0
                    archive.addfile(member, io.BytesIO(data))
    manifest = {
        "crate_sha256": CRATE_SHA,
        "original_header_sha256": HEADER_SHA,
        "modified_header_sha256": sha(modified),
        "original_notice_sha256": NOTICE_SHA,
        "source_archive_sha256": sha(archive_path.read_bytes()),
        "upstream_files": len(files) - 1,
        "added_files": [notice_path],
        "modified_files": [HEADER],
        "release_clearance": False,
    }
    (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print("Local source companion prepared; patent and complete release clearance remain separate.")


if __name__ == "__main__":
    main()
