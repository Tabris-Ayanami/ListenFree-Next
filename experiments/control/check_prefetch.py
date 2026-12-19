"""Event-gated slow/failed next decoder and versioned late result checks."""
import argparse
import asyncio
from io import BytesIO
import json
from pathlib import Path
import tempfile

from core import Core, run_core
from decoder import StreamTrack
from check_reconnect import control, rpc
from prefetch_contract import NextResult


class Fake(StreamTrack):
    def __init__(self, data, gate, fail=False):
        self.data = data
        self.gate = gate
        self.fail = fail
        self.failed = asyncio.Event()
        self.queue = asyncio.Queue(maxsize=4)
        self.prefilled = asyncio.Event()
        self.fragment = b""
        self.done = False
        self.error = None

    async def produce(self):
        await self.gate.wait()
        if self.fail:
            self.failed.set()
            raise ValueError("simulated decoder error")
        await self.queue.put(self.data)
        self.prefilled.set()
        await self.queue.put(None)


async def until(predicate):
    async with asyncio.timeout(5):
        while not predicate():
            await asyncio.sleep(.002)


async def test_core(root, fail):
    go_a,go_b,stop = asyncio.Event(),asyncio.Event(),asyncio.Event()
    a,b = Fake(b"\x11\x00"*2401,go_a),Fake(b"\x22\x00"*1503,go_b,fail)
    sink = BytesIO()
    core = Core([],sink,[a,b])
    box = root/"ctl"
    task = asyncio.create_task(run_core(core,box,stop,[a,b]))
    try:
        go_a.set()
        await until(box.exists)
        snap = (await asyncio.to_thread(rpc,box,{"v":1,"op":"snapshot"}))["snapshot"]
        assert snap["item"]=="item-1" and not go_b.is_set()
        assert (await asyncio.to_thread(rpc,box,control("play",snap)))["ok"]
        await until(lambda:0<core.total)
        assert core.index==0 and core.state=="playing"
        if fail:
            go_b.set()
            await until(b.failed.is_set)
            assert core.index==0 and core.state=="playing"
            await until(lambda:core.state=="error")
            assert core.failure=="decode_failed" and sink.getvalue()==a.data
        else:
            await until(lambda:core.waiting_ticks>=3)
            assert core.buffering and core.total==2401 and not go_b.is_set()
            go_b.set()
            await until(lambda:core.state=="ended")
            assert not core.buffering and sink.getvalue()==a.data+b.data
        return dict(next_failure=fail, first_started_without_next=True,
                    waiting_ticks=core.waiting_ticks,frames=core.total,state=core.state,
                    pcm_byte_exact=True)
    finally:
        stop.set()
        await asyncio.wait_for(task,8)


async def test_late():
    ledger = NextResult("session")
    old_b = ledger.request("B")
    r = asyncio.Event()
    async def old_job():
        await r.wait()
        return ledger.resolve(old_b,b"old B")
    task = asyncio.create_task(old_job())
    c = ledger.request("C")
    assert ledger.resolve(c,b"C")
    assert ledger.take(c)==b"C"
    new_b = ledger.request("B")
    r.set()
    assert await task is False
    assert ledger.take(new_b) is None
    assert ledger.resolve(new_b,b"new B") and ledger.take(new_b)==b"new B"
    assert not ledger.resolve(new_b,b"duplicate")
    return dict(same_item_old_generation_rejected=True, valid_sequence=["C","new B"],
                dropped=ledger.dropped)


async def main(out):
    trials=[]
    for fail in (False,True):
        for _ in range(3):
            with tempfile.TemporaryDirectory(prefix="lf-prefetch-") as d:
                trials.append(await test_core(Path(d),fail))
    report = dict(core_trials=trials,reference_gate=await test_late(),
                  scope="event-gated synthetic decoders; Linux core; no device/online data")
    out.parent.mkdir(parents=True,exist_ok=True)
    out.write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(report))


if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("report",type=Path)
    asyncio.run(main(p.parse_args().report))
