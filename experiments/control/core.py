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

RATE = 48000
FRAMES_PER_TICK = 480
MAX_LINE = 2048


class Core:
    def __init__(self, paths, sink):
        # Small synthetic-only fixture; not a decoder, cache, or real-time output.
        self.tracks = [(f"item-{i+1}", p.read_bytes()) for i, p in enumerate(paths)]
        if not self.tracks or any(not pcm or len(pcm)%2 for _, pcm in self.tracks):
            raise ValueError("expected nonempty mono s16le fixtures")
        self.sink = sink
        self.session = uuid.uuid4().hex
        self.revision = 0
        self.index = 0
        self.position = 0
        self.total = 0
        self.state = "paused"

    def snapshot(self):
        track = self.tracks[self.index][0] if self.index < len(self.tracks) else None
        return dict(v=1, session=self.session, queue_version=1, revision=self.revision,
                    item=track, position_frames=self.position, emitted_frames=self.total,
                    sample_rate=RATE, state=self.state, monotonic_ns=time.monotonic_ns())

    def request(self, msg):
        if not isinstance(msg,dict) or type(msg.get("v")) is not int or msg["v"]!=1:
            return {"ok":False,"error":"bad_protocol"}
        cmd = msg.get("op")
        if cmd=="snapshot":
            return dict(ok=True,snapshot=self.snapshot())
        if cmd not in ("play","pause"):
            return {"ok":False,"error":"unknown_command"}
        if (msg.get("session")!=self.session or
                type(msg.get("queue_version")) is not int or msg["queue_version"]!=1 or
                type(msg.get("revision")) is not int or msg["revision"]!=self.revision or
                msg.get("item")!=self.snapshot()["item"]):
            return dict(ok=False,error="stale",snapshot=self.snapshot())
        if self.state=="ended":
            return dict(ok=False,error="ended",snapshot=self.snapshot())
        desired = "playing" if cmd=="play" else "paused"
        if desired!=self.state:
            self.state=desired
            self.revision+=1
        return dict(ok=True,snapshot=self.snapshot())

    async def tick(self):
        while True:
            await asyncio.sleep(.01)
            if self.state!="playing":
                continue
            budget = FRAMES_PER_TICK
            while budget and self.index < len(self.tracks):
                pcm = self.tracks[self.index][1]
                take = min(budget,len(pcm)//2-self.position)
                pos_bytes = self.position*2
                self.sink.write(pcm[pos_bytes:pos_bytes+2*take])
                self.position+=take
                self.total+=take
                budget-=take
                if 2*self.position==len(pcm):
                    self.index+=1
                    self.position=0
                    self.revision+=1
            if self.index==len(self.tracks):
                self.state="ended"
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


async def serve(box, paths, output):
    mode = box.parent.stat()
    if mode.st_uid != os.getuid() or stat.S_IMODE(mode.st_mode)!=0o700:
        raise ValueError("new mailbox must be in own mode 0700 directory")
    os.umask(0o077)
    stop = asyncio.Event()
    loop = asyncio.get_running_loop()
    loop.add_signal_handler(signal.SIGTERM,stop.set)
    loop.add_signal_handler(signal.SIGINT,stop.set)
    with output.open("xb") as sink:
        core = Core(paths,sink)
        box.mkdir(mode=0o700)
        async with asyncio.TaskGroup() as tasks:
            ticker = tasks.create_task(core.tick())
            mailbox = tasks.create_task(core.mailbox(box))
            await stop.wait()
            ticker.cancel()
            mailbox.cancel()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("mailbox",type=Path)
    ap.add_argument("output",type=Path)
    ap.add_argument("tracks",nargs="+",type=Path)
    a = ap.parse_args()
    asyncio.run(serve(a.mailbox,a.tracks,a.output))


if __name__=="__main__":
    main()
