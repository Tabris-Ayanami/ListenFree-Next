"""Run real separate core and controller processes with synthetic PCM."""
import argparse
import json
from pathlib import Path
import uuid
import struct
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent


def wait_until(check, seconds=5):
    limit = time.monotonic()+seconds
    while not check():
        if time.monotonic()>=limit:
            raise AssertionError("timed out")
        time.sleep(.01)


def rpc(addr, data, raw=False):
    addr = Path(addr)
    token = uuid.uuid4().hex
    tmp = addr/(token+".request.tmp")
    response = addr/(token+".response")
    tmp.write_bytes(data if raw else json.dumps(data).encode())
    tmp.replace(addr/(token+".request"))
    wait_until(response.is_file,2)
    obj = json.loads(response.read_text(encoding="utf-8"))
    response.unlink()
    return obj


def cli(addr, message):
    out = subprocess.run([sys.executable,__file__,"rpc",str(addr),json.dumps(message)],
                         check=True,timeout=4,text=True,capture_output=True)
    return json.loads(out.stdout)


def control(op,snap):
    return {"v":1,"op":op,**{k:snap[k] for k in ("session","queue_version","revision","item")}}


def experiment(root, fixture=None):
    counts=(12017,57613)
    pcm=[b"".join(struct.pack("<h",(i*251+j*3)%30001-15000) for j in range(n))
         for i,n in enumerate(counts,1)]
    paths=[root/"first.raw",root/"second.raw"]
    for p,data in zip(paths,pcm):
        p.write_bytes(data)
    opts = []
    if fixture is not None:
        paths, pcm, opts = fixture(root,paths,pcm,counts)
    addr,sink=root/"mailbox",root/"sink.raw"
    with subprocess.Popen([sys.executable,str(HERE/"core.py"),*opts,addr,sink,*paths],
                          stderr=subprocess.PIPE,text=True) as host:
        try:
            wait_until(lambda:addr.exists() or host.poll() is not None)
            assert host.poll() is None and stat_mode(addr)==0o700
            initial=cli(addr,{"v":1,"op":"snapshot"})["snapshot"]
            assert initial["item"]=="item-1" and initial["state"]=="paused"
            old=cli(addr,control("play",initial))["snapshot"]
            assert old["state"]=="playing"
            # cli() waits for that controller process to exit. No active UI here.
            assert sink.stat().st_size < 2*counts[0], "first controller must exit before crossing tracks"
            wait_until(lambda:sink.stat().st_size>2*counts[0])
            new=cli(addr,{"v":1,"op":"snapshot"})["snapshot"]
            assert new["session"]==old["session"] and new["item"]=="item-2"
            assert new["monotonic_ns"]>old["monotonic_ns"] and new["position_frames"]>0
            assert new["emitted_frames"]==counts[0]+new["position_frames"]
            rejected=cli(addr,control("pause",old))
            assert rejected["error"]=="stale" and rejected["snapshot"]["state"]=="playing"
            fresh=cli(addr,{"v":1,"op":"snapshot"})["snapshot"]
            paused=cli(addr,control("pause",fresh))["snapshot"]
            assert paused["state"]=="paused"
            time.sleep(.06)
            assert cli(addr,{"v":1,"op":"snapshot"})["snapshot"]["emitted_frames"]==paused["emitted_frames"]
            assert cli(addr,control("play",paused))["ok"]
            assert rpc(addr,b"{no json}\n",raw=True)["error"]=="bad_protocol"
            wait_until(lambda:sink.stat().st_size>=2*sum(counts))
            ended=cli(addr,{"v":1,"op":"snapshot"})["snapshot"]
            assert ended["state"]=="ended" and ended["emitted_frames"]==sum(counts)
            assert sink.read_bytes()==b"".join(pcm)
            return dict(verified_frames=sum(counts),reconnected_item=new["item"],
                        snapshot_clock_increased=True,stale_command_rejected=True,
                        fresh_pause_resume=True,malformed_request_rejected=True,
                        pcm_byte_exact=True,decoder_waiting_ticks=ended["waiting_ticks"],environment="Linux simulated PCM output, not sound card")
        finally:
            if host.poll() is None:
                host.terminate()
            try:
                _, errors = host.communicate(timeout=3)
            except subprocess.TimeoutExpired:
                host.kill()
                _, errors = host.communicate()
            if host.returncode:
                raise RuntimeError(errors)


def stat_mode(path):
    return path.stat().st_mode & 0o777


def main():
    if len(sys.argv)>1 and sys.argv[1]=="rpc":
        print(json.dumps(rpc(sys.argv[2],json.loads(sys.argv[3]))))
        return
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument("report",type=Path)
    out=ap.parse_args().report
    results=[]
    for _ in range(3):
        with tempfile.TemporaryDirectory(prefix="lf-reconnect-") as tmp:
            results.append(experiment(Path(tmp)))
    out.parent.mkdir(parents=True,exist_ok=True)
    out.write_text(json.dumps(results,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(results))


if __name__=="__main__":
    main()
