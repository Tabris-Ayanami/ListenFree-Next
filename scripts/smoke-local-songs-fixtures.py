#!/usr/bin/env python3
"""Generate a deterministic synthetic FLAC library for real list-scroll smoke tests."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import struct
import subprocess
import tempfile
import wave


def base_flac():
    with tempfile.TemporaryDirectory() as tmp:
        wav = Path(tmp) / "tone.wav"
        flac = Path(tmp) / "tone.flac"
        with wave.open(str(wav), "wb") as f:
            f.setparams((1, 2, 48000, 0, "NONE", "not compressed"))
            f.writeframes(b"".join(struct.pack("<h", round(2800 * math.sin(i * 2 * math.pi * 220 / 48000))) for i in range(48000)))
        subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-i", str(wav), "-map_metadata", "-1", "-c:a", "flac", str(flac)], check=True)
        return flac.read_bytes()


def read_blocks(data):
    if not data.startswith(b"fLaC"):
        raise ValueError("Not FLAC")
    off = 4
    blocks = []
    while True:
        if off + 4 > len(data):
            raise ValueError("Incomplete block header")
        kind = data[off] & 127
        end = bool(data[off] & 128)
        size = int.from_bytes(data[off+1:off+4], "big")
        off += 4
        if off + size > len(data):
            raise ValueError("Incomplete block")
        blocks.append((kind, data[off:off+size]))
        off += size
        if end:
            return blocks, data[off:]


def comments(tags):
    vendor = b"ListenFree synthetic fixture"
    values = [f"{k}={v}".encode("utf-8") for k, v in tags.items()]
    return struct.pack("<I", len(vendor)) + vendor + struct.pack("<I", len(values)) + b"".join(struct.pack("<I", len(v)) + v for v in values)


def make_track(blocks, audio, tags):
    # Remove preexisting comment/padding. Preserve STREAMINFO and audio bytes.
    blocks = [(kind, value) for kind, value in blocks if kind not in (1, 4)]
    blocks.append((4, comments(tags)))
    result = b"fLaC"
    for i, (kind, value) in enumerate(blocks):
        result += bytes([kind | (128 if i + 1 == len(blocks) else 0)]) + len(value).to_bytes(3, "big") + value
    return result + audio


def main():
    p = argparse.ArgumentParser()
    p.add_argument("output", type=Path)
    p.add_argument("--count", type=int, default=512)
    args = p.parse_args()
    if not 1 <= args.count <= 10000:
        p.error("count must be 1..10000")
    if args.output.exists() or args.output.is_symlink():
        p.error("output exists; refusing overwrite")
    blocks, audio = read_blocks(base_flac())
    args.output.mkdir()
    library = args.output / "library"
    library.mkdir()
    records = []
    for i in range(1, args.count+1):
        number = f"{i:05d}"
        title = f"合成曲目 {number} · 中文长标题用于缩略与虚拟滚动验证" if i % 7 == 0 else f"Synthetic track {number}"
        tags = {"TITLE": title, "ARTIST": f"合成歌手 {i % 13:02d}", "ALBUM": f"合成专辑 {i % 23:02d}", "TRACKNUMBER": str(i)}
        data = make_track(blocks, audio, tags)
        path = library / f"track-{number}.flac"
        path.write_bytes(data)
        records.append({"name": path.name, "tags": tags, "sha256": hashlib.sha256(data).hexdigest()})
    # Verify actual container tags and decode representative first, middle, last tracks.
    for index in sorted({0, args.count//2, args.count-1}):
        expected = records[index]
        file = library / expected["name"]
        probe = json.loads(subprocess.check_output(["ffprobe", "-v", "error", "-show_entries", "format_tags:stream=sample_rate,channels", "-of", "json", str(file)]))
        tags = {key.upper(): value for key, value in probe["format"]["tags"].items()}
        # ffprobe may map TRACKNUMBER to track.
        if "TRACK" in tags:
            tags["TRACKNUMBER"] = tags["TRACK"]
        assert all(tags.get(k) == v for k, v in expected["tags"].items()), probe
        pcm = subprocess.check_output(["ffmpeg", "-v", "error", "-nostdin", "-i", str(file), "-f", "s16le", "-"])
        assert len(pcm) == 48000 * 2, len(pcm)
    (args.output / "verification.json").write_text(json.dumps({"count": args.count, "decoded_samples_per_checked_track": 48000, "synthetic": True, "records": records}, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    print(f"Generated {args.count} distinct tagged FLAC files; representative real decode and tags verified.")


if __name__ == "__main__":
    main()
