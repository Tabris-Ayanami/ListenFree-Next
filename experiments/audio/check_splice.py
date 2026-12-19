"""Run FFmpeg fixture decoding through the same fixed-capacity C++ PCM ring."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile

from probe_codecs import FORMATS, filtered_samples, probe, run, write_wav

here = Path(__file__).resolve().parent
lengths = (18713, 22457)
rate = 48000


def experiment(folder):
    exe = folder / "splice"
    run("g++","-std=c++20","-O2","-Wall","-Wextra","-Wpedantic","-Werror",
        "-pthread",str(here/"splice_probe.cpp"),"-o",str(exe))
    src = filtered_samples(sum(lengths),rate)
    outcomes = []
    for kind in ("flac","mp3_xing","mp3_no_xing","aac_m4a","aac_adts"):
        ext, opts = FORMATS[kind]
        args, expected, discarded = [str(exe)], [], []
        start = 0
        for n, size in enumerate(lengths):
            name = folder / f"{kind}-{n}"
            ref = src[start:start+size]
            start+=size
            write_wav(name.with_suffix(".wav"),ref,rate)
            enc=name.with_suffix(ext)
            run("ffmpeg","-v","error","-nostdin","-i",str(name.with_suffix(".wav")),
                *(opt.format(rate=rate) for opt in opts),str(enc))
            # Raw bytes from real FFmpeg output into the producer. Force mono s16le
            # via the generated inputs; never apply this fixture rule to arbitrary M4A.
            raw=run("ffmpeg","-v","error","-nostdin","-i",str(enc),"-map","0:a:0","-f","s16le","-c:a","pcm_s16le","pipe:1")
            f=name.with_suffix(".raw")
            f.write_bytes(raw)
            if kind == "aac_m4a":
                _, proof=probe(enc,ref,rate)
                assert proof["duration_frames"]==size and proof["oracle_leading_frames"]==0
                args.extend((str(f),str(proof["duration_frames"])))
                expected.append(raw[:2*size])
                discarded.append(len(raw)//2-size)
            else:
                args.extend((str(f),"-"))
                expected.append(raw)
                discarded.append(0)
        out=subprocess.run(args,capture_output=True,check=True,timeout=20)
        info=json.loads(out.stderr)
        assert out.stdout==b"".join(expected)
        assert info["tail_discarded"]==discarded and info["underrun_frames"]==0
        assert info["crossing_callbacks"]==1 and info["short_writes"]>0
        assert info["output_frames"]==sum(map(len,expected))//2
        if kind in {"flac","mp3_xing","aac_m4a"}:
            assert info["output_frames"]==sum(lengths)
        outcomes.append(dict(format=kind,**info))
    fixture = folder/"short.raw"; fixture.write_bytes(b"\0\0")
    odd = folder/"odd.raw"; odd.write_bytes(b"\x01")
    for path, count, error in [(fixture,"2","shorter"),(odd,"-","incomplete"),(fixture,"-5","invalid exact")]:
        out=subprocess.run([str(exe),str(path),count,str(fixture),"-"],capture_output=True,timeout=20)
        assert out.returncode==2 and error.encode() in out.stderr
    return dict(rate=rate,track_frames=lengths,cases=outcomes,bad_inputs_checked=3,
                ffmpeg=run("ffmpeg","-version").decode().splitlines()[0],
                scope="Linux offline files, no device, ready-callback simulation")


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report",type=Path)
    out=parser.parse_args().report
    with tempfile.TemporaryDirectory(prefix="lf-splice-") as tmp:
        result=experiment(Path(tmp))
    out.parent.mkdir(parents=True,exist_ok=True)
    out.write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(result))
