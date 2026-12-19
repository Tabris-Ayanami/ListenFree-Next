"""Bind synthetic source and quality to a queue ticket, not to the track ID."""
import asyncio
import json
from pathlib import Path

from editable_queue import EditableCore

WORKER = Path(__file__).resolve().parents[1] / "sources" / "queue_fixture.mjs"
VARIANTS = {("kw","flac"),("kw","320k"),("wy","flac"),("wy","320k")}
MARKERS = {("kw","flac"):11,("wy","320k"):22,("wy","flac"):33}


class FixtureQueue(EditableCore):
    def __init__(self, first, sink, ready):
        super().__init__(first,sink,None,{"B"})
        self.selection=None
        self.ready=ready

    def request(self,msg):
        if not isinstance(msg,dict) or msg.get("op")!="replace_tail":
            return super().request(msg)
        source,quality=msg.get("source"),msg.get("quality")
        if (not isinstance(source,str) or not isinstance(quality,str) or
                (source,quality) not in VARIANTS):
            return dict(ok=False,error="bad_selection",snapshot=self.snapshot())
        previous=self.selection
        self.selection=(source,quality)
        reply=super().request(msg)
        if not reply["ok"]:
            self.selection=previous
        return reply

    def bind_resolver(self,ticket):
        selection=self.selection
        return lambda: self.resolve_fixture(ticket,selection)

    async def resolve_fixture(self,ticket,selection):
        source,quality=selection
        # The worker is static; callers only control data sent over stdin.
        proc=await asyncio.create_subprocess_exec(
            "node",str(WORKER),stdin=asyncio.subprocess.PIPE,
            stdout=asyncio.subprocess.PIPE,limit=2048)
        ident=f"{ticket.session}:{ticket.generation}"
        expected=dict(ticket=ident,item=ticket.item,source=source,quality=quality)

        async def read():
            raw=await proc.stdout.readline()
            return json.loads(raw)

        try:
            proc.stdin.write(json.dumps(expected).encode()+b"\n")
            await proc.stdin.drain()
            if await read()!=dict(kind="ready",ticket=ident):
                raise ValueError("fixture not ready")
            release=asyncio.get_running_loop().create_future()
            await self.ready.put((ticket,selection,release))
            await release
            proc.stdin.write(b"release\n")
            await proc.stdin.drain()
            proc.stdin.close()
            result=await read()
            if await proc.wait()!=0 or result!=dict(
                expected,kind="resolved",url=f"https://fixture.invalid/{source}/{quality}/{ticket.item}"
            ) or selection not in MARKERS:
                raise ValueError("fixture result mismatch")
            return MARKERS[selection].to_bytes(2,"little")*1931
        finally:
            proc.stdin.close()
            if proc.returncode is None:
                try:
                    proc.kill()
                except ProcessLookupError:
                    pass
                await proc.wait()
