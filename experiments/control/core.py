"""Cloud local process experiment. Fixed format, synthetic PCM, file sink."""
import argparse
import asyncio
import json
import os
from pathlib import Path
import signal
import re
import stat
import time
import uuid

from decoder import StreamTrack

RATE = 48000
FRAMES_PER_TICK = 480
MAX_LINE = 2048


class Core:
    def __init__(self, paths, sink, streams=None):
        # Small synthetic-only fixture; not a decoder, cache, or real-time output.
        inputs = streams if streams is not None else [p.read_bytes() for p in paths]
        self.tracks = [(f"item-{i+1}", src) for i,src in enumerate(inputs)]
        if not inputs or (streams is None and any(not pcm or len(pcm)%2 for pcm in inputs)):
            raise ValueError("expected nonempty mono s16le fixtures")
        self.sink = sink
        self.session = uuid.uuid4().hex
        self.revision = 0
        self.queue_version = 1
        self.index = 0
        self.position = 0
        self.total = 0
        self.state = "paused"
        self.waiting_ticks = 0
        self.buffering = False
        self.failure = None

    def snapshot(self):
        track = self.tracks[self.index][0] if self.index < len(self.tracks) else None
        return dict(v=1, session=self.session, queue_version=self.queue_version, revision=self.revision,
                    item=track, position_frames=self.position, emitted_frames=self.total,
                    sample_rate=RATE, state=self.state, monotonic_ns=time.monotonic_ns(),
                    waiting_ticks=self.waiting_ticks, buffering=self.buffering, failure=self.failure)

    def request(self, msg):
        if not isinstance(msg,dict) or type(msg.get("v")) is not int or msg["v"]!=1:
            return {"ok":False,"error":"bad_protocol"}
        cmd = msg.get("op")
        if cmd=="snapshot":
            return dict(ok=True,snapshot=self.snapshot())
        if cmd not in ("play","pause"):
            return {"ok":False,"error":"unknown_command"}
        if not self.matches(msg):
            return dict(ok=False,error="stale",snapshot=self.snapshot())
        if self.state in ("ended","error"):
            return dict(ok=False,error=self.state,snapshot=self.snapshot())
        desired = "playing" if cmd=="play" else "paused"
        if desired!=self.state:
            self.state=desired
            if desired=="paused":
                self.buffering=False
            self.revision+=1
        return dict(ok=True,snapshot=self.snapshot())

    def matches(self,msg):
        return (msg.get("session")==self.session and
                type(msg.get("queue_version")) is int and msg["queue_version"]==self.queue_version and
                type(msg.get("revision")) is int and msg["revision"]==self.revision and
                msg.get("item")==self.snapshot()["item"])

    def refill(self, waiting_tick=True):
        """At the end of loaded items, wait or end if no next item exists."""
        self.state = "ended"
        self.buffering = False
        return False

    async def tick(self):
        while True:
            await asyncio.sleep(.01)
            if self.state!="playing":
                continue
            budget = FRAMES_PER_TICK
            while budget:
                if self.index == len(self.tracks) and not self.refill():
                    break
                pcm = self.tracks[self.index][1]
                if isinstance(pcm, StreamTrack):
                    if pcm.error is not None:
                        self.state="error"
                        self.failure=pcm.error
                        self.buffering=False
                        self.revision+=1
                        break
                    data = pcm.take(budget)
                    ended = pcm.done
                    if not data and not ended:
                        self.waiting_ticks += 1
                        self.buffering=True
                        break
                else:
                    pos_bytes = self.position*2
                    data = pcm[pos_bytes:pos_bytes+2*budget]
                    ended = pos_bytes+len(data)==len(pcm)
                self.buffering=False
                take = len(data)//2
                self.sink.write(data)
                self.position+=take
                self.total+=take
                budget-=take
                if ended:
                    self.index+=1
                    self.position=0
                    self.revision+=1
            if self.index==len(self.tracks) and not budget and self.state=="playing":
                self.refill(False)
            self.sink.flush()

    async def mailbox(self, directory):
        # Only the owner-created test directory. Serialized local test requests.
        while True:
            for p in sorted(directory.glob("*.request")):
                token = p.stem
                if not re.fullmatch("[0-9a-f]{32}",token) or p.is_symlink():
                    continue
                if not stat.S_ISREG(p.stat().st_mode):
                    continue
                with p.open("rb") as f:
                    raw = f.read(MAX_LINE+1)
                try:
                    msg = json.loads(raw) if len(raw) <= MAX_LINE else None
                except (ValueError,RecursionError):
                    msg = None
                result = self.request(msg)
                tmp = directory/(token+".response.tmp")
                tmp.write_text(json.dumps(result,separators=(",",":")),encoding="utf-8")
                tmp.replace(directory/(token+".response"))
                p.unlink()
            await asyncio.sleep(.005)


async def serve(box, paths, output, stream_limits):
    mode = box.parent.stat()
    if mode.st_uid != os.getuid() or stat.S_IMODE(mode.st_mode)!=0o700:
        raise ValueError("new mailbox must be in own mode 0700 directory")
    os.umask(0o077)
    stop = asyncio.Event()
    loop = asyncio.get_running_loop()
    loop.add_signal_handler(signal.SIGTERM,stop.set)
    loop.add_signal_handler(signal.SIGINT,stop.set)
    with output.open("xb") as sink:
        streams = None
        if stream_limits is not None:
            if len(paths)!=2 or len(stream_limits)!=2:
                raise ValueError("streaming experiment accepts exactly two fixture tracks")
            streams = [StreamTrack(p,n) for p,n in zip(paths,stream_limits)]
        core = Core(paths,sink,streams)
        await run_core(core,box,stop,streams or [])


async def load_track(stream, initial):
    try:
        await stream.produce()
    except (ValueError,OSError,TimeoutError):
        if initial and not stream.prefilled.is_set():
            raise
        stream.error="decode_failed"


async def run_core(core, box, stop, streams):
    async with asyncio.TaskGroup() as tasks:
        jobs = [tasks.create_task(load_track(s,i==0)) for i,s in enumerate(streams)]
        if streams:
            await asyncio.wait_for(streams[0].prefilled.wait(),15)
        box.mkdir(mode=0o700)
        running = (tasks.create_task(core.tick()),tasks.create_task(core.mailbox(box)),*jobs)
        await stop.wait()
        for job in running:
            job.cancel()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--decode",nargs=2,metavar=("FRAMES1","FRAMES2"),
                    help="FFmpeg local fixtures; use a verified sample count or - for unknown")
    ap.add_argument("mailbox",type=Path)
    ap.add_argument("output",type=Path)
    ap.add_argument("tracks",nargs="+",type=Path)
    a = ap.parse_args()
    limits = None if a.decode is None else [None if s=="-" else int(s) for s in a.decode]
    asyncio.run(serve(a.mailbox,a.tracks,a.output,limits))


if __name__=="__main__":
    main()
