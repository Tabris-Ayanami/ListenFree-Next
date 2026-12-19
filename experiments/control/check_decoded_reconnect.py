"""Cloud-only end-to-end compressed fixtures, process disconnect and exact PCM sink."""
import argparse
from fractions import Fraction
import json
from pathlib import Path
import subprocess
import tempfile

from check_reconnect import HERE, experiment
import sys


def run(*cmd):
    x = subprocess.run(cmd,capture_output=True,check=False,timeout=30)
    if x.returncode:
        raise RuntimeError(x.stderr.decode(errors="replace"))
    return x.stdout


def fixtures(root, raw, pcm, lengths):
    flac, m4a = root/"first.flac",root/"second.m4a"
    for i,(tgt,opts) in enumerate(((flac,["-c:a","flac"]),
                                 (m4a,["-c:a","aac","-b:a","192k","-movie_timescale","48000"]))):
        run("ffmpeg","-v","error","-nostdin","-f","s16le","-ar","48000","-ac","1",
            "-i",str(raw[i]),*opts,str(tgt))
    meta = json.loads(run("ffprobe","-v","error","-select_streams","a:0","-show_streams",
                          "-show_packets","-of","json",str(m4a)))
    stream = meta["streams"][0]
    exact = int(stream["duration_ts"])*Fraction(stream["time_base"])*48000
    assert exact == lengths[1] and stream["sample_rate"]=="48000"
    assert any(s.get("skip_samples",0)>0 for p in meta["packets"] for s in p.get("side_data_list",[]))
    pcm2 = run("ffmpeg","-v","error","-nostdin","-i",str(m4a),"-af",f"atrim=end_sample={int(exact)}",
               "-f","s16le","-c:a","pcm_s16le","pipe:1")
    assert len(pcm2)==2*lengths[1]
    return [flac,m4a],[pcm[0],pcm2],["--decode","-",str(int(exact))]


def wrong_rate(root):
    f = root/"wrong.flac"
    raw = root/"wrong.raw"
    raw.write_bytes(b"\0"*8000)
    run("ffmpeg","-v","error","-nostdin","-f","s16le","-ar","44100","-ac","1",
        "-i",str(raw),"-c:a","flac",str(f))
    x = subprocess.run([sys.executable,str(HERE/"core.py"),"--decode","-","-",
                        str(root/"mailbox"),str(root/"sink.raw"),str(f),str(f)],
                       capture_output=True,timeout=10)
    assert x.returncode!=0 and b"requires 48 kHz mono" in x.stderr
    assert not (root/"mailbox").exists()


def wrong_frame_count(root):
    f = root/"short.flac"
    raw = root/"short.raw"
    raw.write_bytes(b"\0"*8000)
    run("ffmpeg","-v","error","-nostdin","-f","s16le","-ar","48000","-ac","1",
        "-i",str(raw),"-c:a","flac",str(f))
    x = subprocess.run([sys.executable,str(HERE/"core.py"),"--decode","4100","-",
                        str(root/"mailbox"),str(root/"sink.raw"),str(f),str(f)],
                       capture_output=True,timeout=10)
    assert x.returncode!=0 and b"shorter than verified" in x.stderr
    assert not (root/"mailbox").exists()

def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("report",type=Path)
    out=ap.parse_args().report
    runs=[]
    for _ in range(3):
        with tempfile.TemporaryDirectory(prefix="lf-compressed-") as tmp:
            runs.append(experiment(Path(tmp),fixtures))
    for check in (wrong_rate,wrong_frame_count):
        with tempfile.TemporaryDirectory(prefix="lf-invalid-") as tmp:
            check(Path(tmp))
    out.parent.mkdir(parents=True,exist_ok=True)
    report=dict(formats=["FLAC","AAC/M4A"],ffmpeg=run("ffmpeg","-version").decode().splitlines()[0],
                compressed_track_stream_buffer="4 chunks of at most 4096 bytes per Python queue",
                validation="FLAC equals source; AAC output equals independent FFmpeg decode and fixture-specific trim",
                runs=runs,invalid_fixture_cases_passed=2)
    out.write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(report))


if __name__=="__main__":
    main()
