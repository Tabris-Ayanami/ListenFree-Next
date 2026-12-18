"""FFmpeg trim regression on generated continuous PCM, cut at non-codec boundaries."""
import argparse
from array import array
from fractions import Fraction
import json
import math
from pathlib import Path
import random
import subprocess
import sys
import tempfile
import wave

FORMATS = {
    "flac": (".flac", ["-c:a", "flac"]),
    "mp3_xing": (".mp3", ["-c:a", "libmp3lame", "-b:a", "192k", "-write_xing", "1"]),
    "mp3_no_xing": (".mp3", ["-c:a", "libmp3lame", "-b:a", "192k", "-write_xing", "0"]),
    "aac_m4a": (".m4a", ["-c:a", "aac", "-b:a", "192k", "-movie_timescale", "{rate}"]),
    "aac_adts": (".aac", ["-c:a", "aac", "-b:a", "192k", "-f", "adts"]),
}


def run(*args):
    result = subprocess.run(args, capture_output=True, timeout=30, check=False)
    if result.returncode:
        raise RuntimeError(f"{args[0]} failed: {result.stderr.decode(errors='replace')}")
    return result.stdout


def filtered_samples(n, rate):
    rng = random.Random(720035)
    freqs = [rng.randrange(220, 7500) for _ in range(9)]
    phase = [rng.random()*math.tau for _ in freqs]
    return array("h", (round(sum(1600*math.sin(math.tau*f*i/rate+p)
                                for f,p in zip(freqs,phase))) for i in range(n)))


def s16_buffer(raw):
    samples = array("h")
    samples.frombytes(raw)
    if sys.byteorder != "little":
        samples.byteswap()
    return samples


def write_wav(path, data, rate):
    with wave.open(str(path), "wb") as w:
        w.setparams((1,2,rate,0,"NONE","not compressed"))
        native = data[:]
        if sys.byteorder != "little":
            native.byteswap()
        w.writeframes(native.tobytes())


def lag(ref, decoded):
    """Oracle diagnostics only. Never use detected signal shifts to trim real tracks."""
    indices = range(600,3600,12)
    values = [ref[i] for i in indices]
    norm = sum(x*x for x in values)
    best = (float("-inf"),0)
    for offset in range(-160,2305):
        other = [decoded[i+offset] for i in indices]
        energy = sum(x*x for x in other)
        if energy:
            score = sum(x*y for x,y in zip(values,other))/math.sqrt(norm*energy)
            if score > best[0]:
                best = (score,offset)
    return best[1],round(best[0],6)


def probe(tgt, ref, rate):
    meta = json.loads(run("ffprobe","-v","error","-select_streams","a:0","-show_streams",
                          "-show_packets","-of","json",str(tgt)))
    stream, packets = meta["streams"][0],meta["packets"]
    assert stream["sample_rate"] == str(rate) and stream["channels"] == 1
    sides = [s for p in packets for s in p.get("side_data_list",[]) if s.get("side_data_type")=="Skip Samples"]
    stated = None
    if stream.get("duration_ts") is not None:
        frames = int(stream["duration_ts"])*Fraction(stream["time_base"])*rate
        stated = int(frames) if frames.denominator == 1 else None
    raw = run("ffmpeg","-v","error","-nostdin","-i",str(tgt),"-map","0:a:0","-f","s16le","-c:a","pcm_s16le","pipe:1")
    decoded = s16_buffer(raw)
    shift, corr = lag(ref,decoded)
    # Nonzero lag or low confidence prevents claiming the leading boundary exact.
    tail = len(decoded)-len(ref)-shift if corr >= .96 and shift >= 0 else None
    return decoded,dict(input_frames=len(ref),decoded_frames=len(decoded),duration_frames=stated,
                        oracle_leading_frames=shift if corr >= .96 else None,alignment_correlation=corr,
                        oracle_trailing_frames=tail,
                        packet_skip_samples=sum(int(s.get("skip_samples",0)) for s in sides),
                        packet_discard_padding=sum(int(s.get("discard_padding",0)) for s in sides))


def experiment(folder,rate):
    lengths = (18713,22457)
    source = filtered_samples(sum(lengths),rate)
    parts = [source[:lengths[0]],source[lengths[0]:]]
    runs = []
    for fmt,(ext,flags) in FORMATS.items():
        records, combined = [],array("h")
        checked_tail_trim = array("h")
        for i,ref in enumerate(parts):
            wav,tgt = folder/f"part{i}.wav", folder/f"{fmt}-{rate}-{i}{ext}"
            write_wav(wav,ref,rate)
            run("ffmpeg","-v","error","-nostdin","-y","-i",str(wav),
                *(f.format(rate=rate) for f in flags),str(tgt))
            samples, row = probe(tgt,ref,rate)
            records.append(row)
            combined.extend(samples)
            if fmt == "aac_m4a":
                # Exercise the trim only for our controlled exact-timebase fixtures.
                assert row["duration_frames"] == len(ref)
                assert row["oracle_leading_frames"] == 0 and len(samples) >= len(ref)
                trimmed = s16_buffer(run("ffmpeg","-v","error","-nostdin","-i",str(tgt),
                    "-map","0:a:0","-af",f"atrim=end_sample={row['duration_frames']}",
                    "-f","s16le","-c:a","pcm_s16le","pipe:1"))
                assert len(trimmed) == len(ref) and trimmed == samples[:len(ref)]
                checked_tail_trim.extend(trimmed)
        if fmt == "flac":
            assert combined == source, "FLAC two-track splice must match the source exactly"
        runs.append(dict(rate=rate,format=fmt,tracks=records,
                         joined_extra_frames=len(combined)-sum(lengths),
                         controlled_trim_joined_frames=len(checked_tail_trim) if fmt=="aac_m4a" else None,
                         lossless_bit_exact=combined==source if fmt=="flac" else None))
    return runs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report",type=Path)
    out = parser.parse_args().report
    items = []
    with tempfile.TemporaryDirectory(prefix="lf-codecs-") as tmp:
        for rate in (44100,48000):
            items.extend(experiment(Path(tmp),rate))
    report = dict(ffmpeg=run("ffmpeg","-version").decode().splitlines()[0],
                  ffprobe=run("ffprobe","-version").decode().splitlines()[0],
                  scope="CPU file decoding on Linux; no output device",
                  note="oracle uses known synthetic PCM; never infer trims on arbitrary audio from this search",
                  runs=items)
    out.parent.mkdir(parents=True,exist_ok=True)
    out.write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    for r in items:
        print(r["rate"],r["format"],r["joined_extra_frames"],
              [(t["oracle_leading_frames"],t["oracle_trailing_frames"],t["duration_frames"]) for t in r["tracks"]])


if __name__ == "__main__":
    main()
