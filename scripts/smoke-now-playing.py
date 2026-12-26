#!/usr/bin/env python3
"""Generate and verify synthetic local FLAC / artwork / lyric fixtures.
No private input, network, or player simulation. Requires ffmpeg and ffprobe.
"""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import wave
import zlib

RATE = 48000
COVER_SIZE = 512
TRACKS = [
    ("01-karaoke", "合成测试：很长的中文歌曲标题用于窄窗口显示与省略号验证", "合成歌手甲", "合成专辑甲", 24, 109, 0, "krc"),
    ("02-lines", "合成第二曲 · 仅逐行歌词", "合成歌手乙", "合成专辑乙", 20, 137, None, "lrc"),
    ("03-no-lyrics", "Synthetic C · No lyrics", "Synthetic C", "Synthetic album C", 12, 151, 1, None),
]


def run(cmd):
    return subprocess.run(cmd, check=True, stdout=subprocess.PIPE).stdout


def cover(path, variant):
    # Original geometric art, intentionally asymmetric and distinct per album.
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    raw = bytearray()
    for y in range(COVER_SIZE):
        raw.append(0)
        for x in range(COVER_SIZE):
            disk = (x - 180) ** 2 + (y - 260) ** 2 < 115 ** 2
            rgb = (235, 175, 45) if disk else (32 + x // 4, 40 + y // 4, 160 - x // 8)
            if variant:
                rgb = (rgb[2], rgb[0], rgb[1])
            raw.extend(rgb)
    header = struct.pack(">IIBBBBB", COVER_SIZE, COVER_SIZE, 8, 2, 0, 0, 0)
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                     + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def wave_pcm(path, seconds, period):
    def sample(n, p):
        phase = n % p
        return min(phase, p - phase) * 6000 // (p // 2) - 3000
    # Bounded per-second buffers, deterministic 16-bit stereo waveform.
    h = hashlib.sha256()
    with wave.open(str(path), "wb") as out:
        out.setparams((2, 2, RATE, 0, "NONE", "not compressed"))
        for start in range(0, RATE * seconds, RATE):
            buf = bytearray(RATE * 4)
            for i in range(RATE):
                struct.pack_into("<hh", buf, 4 * i, sample(start + i, period),
                                 sample(start + i, period + 26))
            out.writeframesraw(buf)
            h.update(buf)
    return h.hexdigest()


def verify(ffmpeg, ffprobe, flac, tags, seconds, png, expected_pcm):
    meta = json.loads(run([ffprobe, "-v", "error", "-show_format", "-show_streams",
                           "-of", "json", str(flac)]))
    audio = [s for s in meta["streams"] if s["codec_type"] == "audio"]
    pics = [s for s in meta["streams"] if s["codec_type"] == "video"]
    actual_tags = {k.lower(): v for k, v in meta["format"]["tags"].items()}
    if len(audio) != 1 or audio[0]["codec_name"] != "flac" or audio[0]["sample_rate"] != str(RATE) or audio[0]["channels"] != 2:
        raise RuntimeError("Unexpected FLAC audio format")
    if any(actual_tags.get(k) != v for k, v in tags.items()):
        raise RuntimeError("Metadata mismatch")
    if png is None:
        if pics:
            raise RuntimeError("Coverless track unexpectedly contains a picture")
    else:
        if len(pics) != 1 or pics[0]["disposition"]["attached_pic"] != 1 or (pics[0]["width"], pics[0]["height"]) != (COVER_SIZE, COVER_SIZE):
            raise RuntimeError("Unexpected embedded picture")
        extracted = run([ffmpeg, "-v", "error", "-i", str(flac), "-map", "0:v:0",
                         "-c:v", "copy", "-f", "image2pipe", "-"])
        if extracted != png.read_bytes():
            raise RuntimeError("Embedded art is not byte-identical")
    pcm = run([ffmpeg, "-v", "error", "-i", str(flac), "-map", "0:a:0",
               "-c:a", "pcm_s16le", "-f", "s16le", "-"])
    if len(pcm) != seconds * RATE * 4 or hashlib.sha256(pcm).hexdigest() != expected_pcm:
        raise RuntimeError("FLAC round-trip PCM mismatch")
    return {"file": flac.name, "tags": tags, "frames": seconds * RATE,
            "embedded_cover_sha256": None if png is None else hashlib.sha256(png.read_bytes()).hexdigest(),
            "pcm_sha256": expected_pcm, "flac_sha256": hashlib.sha256(flac.read_bytes()).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="new output directory (must not exist)")
    args = parser.parse_args()
    ffmpeg, ffprobe = shutil.which("ffmpeg"), shutil.which("ffprobe")
    if not (ffmpeg and ffprobe):
        parser.error("ffmpeg and ffprobe must be on PATH")
    dest = args.destination.resolve()
    dest.mkdir()  # Fail closed: never overwrite an existing directory.
    library = dest / "library"
    library.mkdir()
    report = []
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        tmp = Path(tmp)
        for stem, title, artist, album, duration, period, art, lyric in TRACKS:
            wav, flac = tmp / (stem + ".wav"), library / (stem + ".flac")
            expected_pcm = wave_pcm(wav, duration, period)
            tags = dict(title=title, artist=artist, album=album, track="1")
            png = None
            cmd = [ffmpeg, "-v", "error", "-nostdin", "-n", "-i", str(wav)]
            if art is not None:
                png = tmp / (stem + ".png")
                cover(png, art)
                cmd += ["-i", str(png), "-map", "0:a:0", "-map", "1:v:0",
                        "-c:v", "copy", "-disposition:v:0", "attached_pic"]
            else:
                cmd += ["-map", "0:a:0"]
            cmd += ["-c:a", "flac", "-map_metadata", "-1"]
            for key, val in tags.items():
                cmd += ["-metadata", f"{key}={val}"]
            run(cmd + [str(flac)])
            result = verify(ffmpeg, ffprobe, flac, tags, duration, png, expected_pcm)
            result["lyric"] = lyric
            report.append(result)
            if lyric == "krc":
                # UTF-8 plaintext sidecar supported by Meliora, not encrypted KRC.
                # Independent synthetic auxiliary streams exercise the original
                # translation/romanization order without changing word timing.
                auxiliary = {"content": [
                    {"type": 1, "lyricContent": [["Timed diagnostic"], ["Seek diagnostic"],
                                               ["Mixed glyph diagnostic"], ["End of synthetic test"]]},
                    {"type": 0, "lyricContent": [["zhu zi ce"], ["shi jin du"],
                                               ["Synth · CPU · bian yuan"], ["he cheng zhong dian"]]},
                ]}
                encoded = base64.b64encode(json.dumps(auxiliary, ensure_ascii=False).encode("utf-8")).decode("ascii")
                flac.with_suffix(".krc").write_text(
                    f"[language:{encoded}]\n"
                    "[1000,3000]<0,1000,0>逐<1000,1000,0>字<2000,1000,0>测\n"
                    "[6500,3000]<0,700,0>试<700,1300,0>进<2000,1000,0>度\n"
                    # Adjacent Latin syllables for sustained emphasis, then
                    # a visibly colored emoji and short/long CJK tokens.
                    "[10500,4500]<0,500,0>Syn<500,700,0>th<1200,280,0> <1480,900,0>🔷 <2380,500,0>CPU<2880,1620,0>边缘\n"
                    "[16000,4000]<0,2000,0>合成<2000,2000,0>终点\n",
                    encoding="utf-8")
                flac.with_suffix(".lrc").write_text(
                    "[00:01.00]此行仅用于检验 KRC 优先级\n", encoding="utf-8")
            elif lyric == "lrc":
                flac.with_suffix(".lrc").write_text(
                    "[00:00.50]第二曲开始\n[00:08.25]仅按行显示\n[00:18.00]第二曲结束\n",
                    encoding="utf-8")
    manifest = {"ffmpeg": run([ffmpeg, "-version"]).decode().splitlines()[0],
                "ffprobe": run([ffprobe, "-version"]).decode().splitlines()[0],
                "sample_rate": RATE, "channels": 2, "tracks": report}
    (dest / "verification.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"Verified {len(report)} FLAC files in {library}; see verification.json")


if __name__ == "__main__":
    main()
