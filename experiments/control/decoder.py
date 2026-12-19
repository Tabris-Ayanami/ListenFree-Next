"""Bounded FFmpeg subprocess source for the two-track offline control experiment."""
import asyncio
import json

CHUNK = 4096
QUEUED_CHUNKS = 4


class StreamTrack:
    def __init__(self, path, exact_frames=None):
        self.path = path.resolve(strict=True)
        if not self.path.is_file():
            raise ValueError("a local test file is required")
        if exact_frames is not None and (type(exact_frames) is not int or exact_frames <= 0):
            raise ValueError("invalid verified frame count")
        self.limit = exact_frames
        self.queue = asyncio.Queue(maxsize=QUEUED_CHUNKS)
        self.prefilled = asyncio.Event()
        self.fragment = b""
        self.done = False
        self.error = None
        self.discarded_frames = 0

    def take(self, frames):
        if not self.fragment and not self.done and not self.queue.empty():
            part = self.queue.get_nowait()
            if part is None:
                self.done = True
            else:
                self.fragment = part
        data, self.fragment = self.fragment[:2*frames], self.fragment[2*frames:]
        return data

    async def produce(self):
        probe = await asyncio.create_subprocess_exec(
            "ffprobe","-v","error","-select_streams","a:0","-show_entries",
            "stream=sample_rate,channels","-of","json",str(self.path),
            stdout=asyncio.subprocess.PIPE,stderr=asyncio.subprocess.DEVNULL)
        try:
            info, _ = await asyncio.wait_for(probe.communicate(),10)
            if probe.returncode or json.loads(info).get("streams") != [{"sample_rate":"48000","channels":1}]:
                raise ValueError("fixed-format experiment requires 48 kHz mono")
        finally:
            if probe.returncode is None:
                probe.kill()
                await probe.wait()
        proc = await asyncio.create_subprocess_exec(
            "ffmpeg","-v","error","-nostdin","-i",str(self.path),"-map","0:a:0",
            "-f","s16le","-c:a","pcm_s16le","pipe:1",limit=2*CHUNK,
            stdout=asyncio.subprocess.PIPE,stderr=asyncio.subprocess.DEVNULL)
        kept = 0
        try:
            while True:
                try:
                    block = await asyncio.wait_for(proc.stdout.readexactly(CHUNK),10)
                except asyncio.IncompleteReadError as e:
                    block = e.partial
                if len(block)%2:
                    raise ValueError("partial PCM frame")
                frames = len(block)//2
                valid = frames if self.limit is None else min(frames,self.limit-kept)
                if valid:
                    await self.queue.put(block[:2*valid])
                    kept += valid
                    if self.queue.full():
                        self.prefilled.set()
                self.discarded_frames += frames-valid
                if len(block)<CHUNK:
                    break
            if await asyncio.wait_for(proc.wait(),10):
                raise ValueError("FFmpeg decode failed")
            if self.limit is not None and kept!=self.limit:
                raise ValueError("decode shorter than verified frame count")
            self.prefilled.set()
            await self.queue.put(None)
        finally:
            if proc.returncode is None:
                proc.kill()
                # Drain the pipe so process reaping cannot wait for an unread buffer.
                await proc.communicate()
