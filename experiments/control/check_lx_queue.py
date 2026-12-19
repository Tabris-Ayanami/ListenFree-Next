"""Run synthetic source callbacks in real Node children behind the control mailbox."""
import argparse
import asyncio
from io import BytesIO
import json
from pathlib import Path
import tempfile

from check_prefetch import until
from check_reconnect import cli, control
from core import run_core
from lx_queue_bridge import FixtureQueue


async def trial(root, old, new, order):
    launched=asyncio.Queue()
    pcm_a=b"\x42\x00"*24017
    sink=BytesIO()
    core=FixtureQueue(pcm_a,sink,launched)
    box=root/"control"
    stop=asyncio.Event()
    task=asyncio.create_task(run_core(core,box,stop,[]))

    async def request(data):
        return await asyncio.to_thread(cli,box,data)

    async def snapshot():
        return (await request({"v":1,"op":"snapshot"}))["snapshot"]

    async def plan(now,selection):
        return await request(dict(control("replace_tail",now),tail=["B"],
                                  source=selection[0],quality=selection[1]))

    async def ready(selection):
        ticket,actual,release=await asyncio.wait_for(launched.get(),2)
        assert actual==selection and ticket.item=="B"
        return ticket,release

    await until(box.is_dir)
    try:
        if order=="unsupported":
            queued=await plan(await snapshot(),("kw","320k"))
            assert queued["ok"]
            assert (await request(control("play",queued["snapshot"])))["ok"]
            await until(lambda:core.state=="error")
            end=await snapshot()
            assert end["failure"]=="prefetch_failed" and sink.getvalue()==pcm_a
            assert core.played_order==["A"] and launched.empty()
            return dict(case="unsupported-quality",frames=end["emitted_frames"],
                        no_downgrade=True,previous_pcm_unchanged=True)

        queued=await plan(await snapshot(),old)
        assert queued["ok"]
        old_ticket,release_old=await ready(old)
        assert (await request(control("play",queued["snapshot"])))["ok"]
        await until(lambda:core.total>0)
        playing=await snapshot()
        replaced=await plan(playing,new)
        assert replaced["ok"] and replaced["snapshot"]["item"]=="A"
        assert replaced["snapshot"]["queue_version"]==playing["queue_version"]+1
        new_ticket,release_new=await ready(new)
        assert new_ticket.generation>old_ticket.generation
        assert (await plan(playing,old))["error"]=="stale"
        await until(lambda:core.buffering)
        assert sink.getvalue()==pcm_a
        if order=="old-first":
            release_old.set_result(None)
            await until(lambda:core.gate.dropped==1)
            snapshot_mid=await snapshot()
            assert snapshot_mid["failure"] is None and snapshot_mid["buffering"]
            assert core.gate.current==new_ticket and core.gate.ready is None
            assert sink.getvalue()==pcm_a
            release_new.set_result(None)
        else:
            release_new.set_result(None)
            await until(lambda:core.state=="ended")
            release_old.set_result(None)
            await until(lambda:core.gate.dropped==1)
        await until(lambda:core.state=="ended")
        end=await snapshot()
        expected_mark={("wy","flac"):b"\x21\x00",("wy","320k"):b"\x16\x00"}[new]
        assert sink.getvalue()==pcm_a+expected_mark*1931
        assert end["failure"] is None and end["stale_results"]==1 and not end["buffering"]
        assert end["emitted_frames"]==25948 and core.played_order==["A","B"]
        return dict(case=order,old=list(old),new=list(new),frames=end["emitted_frames"],stale_results=1,
                    pcm_byte_exact=True,stale_control_rejected=True)
    finally:
        stop.set()
        try:
            await asyncio.wait_for(task,6)
        finally:
            await core.close_resolvers()


async def main(out):
    rows=[]
    changes=[(("kw","flac"),("wy","flac")),
             (("kw","flac"),("wy","320k")),
             (("wy","flac"),("wy","320k"))]
    for old,new,order in [(a,b,o) for a,b in changes for o in ["old-first","new-first"]]+[
            (None,None,"unsupported")]:
        with tempfile.TemporaryDirectory(prefix="lf-lx-queue-") as d:
            rows.append(await trial(Path(d),old,new,order))
    data=dict(scope="Linux mailbox + Node synthetic callbacks + offline synthetic PCM; no device or network",
              cases=rows)
    out.parent.mkdir(parents=True,exist_ok=True)
    out.write_text(json.dumps(data,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(data))

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("report",type=Path)
    asyncio.run(main(p.parse_args().report))
