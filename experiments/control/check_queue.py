"""Exercise stale async result acceptance from the actual control mailbox."""
import argparse
import asyncio
from io import BytesIO
import json
from pathlib import Path
import tempfile

from check_prefetch import until
from check_reconnect import cli, control
from core import run_core
from editable_queue import EditableCore


async def trial(root):
    launched = asyncio.Queue()
    release = {}
    samples = {"A": b"\x11\x00"*24017, "C": b"\x22\x00"*6013,
               "old B": b"\x33\x00"*3761,"new B": b"\x44\x00"*3761}

    async def resolver(generation):
        f=asyncio.get_running_loop().create_future()
        release[generation]=f
        await launched.put(generation)
        return await f

    async def request(payload):
        return await asyncio.to_thread(cli,box,payload)

    async def snapshot():
        return (await request({"v":1,"op":"snapshot"}))["snapshot"]

    async def plan(s,tail):
        return await request(dict(control("replace_tail",s),tail=tail))

    sink=BytesIO()
    core=EditableCore(samples["A"],sink,resolver,{"B","C"})
    stop=asyncio.Event()
    box=root/"control"
    task=asyncio.create_task(run_core(core,box,stop,[]))
    try:
        await until(box.is_dir)
        initial=await snapshot()
        assert (await plan(initial,["B","B"]))["error"]=="bad_tail"
        first=(await plan(initial,["B"]))["snapshot"]
        old_b=await asyncio.wait_for(launched.get(),2)
        assert old_b.item=="B" and first["queue_version"]==2
        awake=(await request(control("play",first)))["snapshot"]
        await until(lambda:core.total>0)
        changed=(await plan(awake,["C","B"]))["snapshot"]
        assert changed["queue_version"]==3 and changed["item"]=="A"
        c=await asyncio.wait_for(launched.get(),2)
        assert c.item=="C"
        assert (await plan(awake,["B"]))["error"]=="stale"
        await until(lambda:core.waiting_ticks>=3)
        assert sink.getvalue()==samples["A"] and (await snapshot())["buffering"]
        release[c].set_result(samples["C"])
        new_b=await asyncio.wait_for(launched.get(),2)
        assert new_b.item=="B" and new_b.generation>old_b.generation
        release[old_b].set_result(samples["old B"])
        await until(lambda:core.gate.dropped==1)
        assert core.gate.current==new_b and core.gate.ready is None
        await until(lambda:core.buffering)
        assert sink.getvalue()==samples["A"]+samples["C"]
        release[new_b].set_result(samples["new B"])
        await until(lambda:core.state=="ended")
        expected=samples["A"]+samples["C"]+samples["new B"]
        final=await snapshot()
        assert sink.getvalue()==expected and final["emitted_frames"]==len(expected)//2
        assert core.played_order==["A","C","B"] and final["stale_results"]==1
        return dict(order=core.played_order,frames=final["emitted_frames"],
                    stale_results=final["stale_results"],queue_version=final["queue_version"],
                    waiting_ticks=final["waiting_ticks"],pcm_byte_exact=True,
                    stale_control_rejected=True,duplicate_id_tail_rejected=True)
    finally:
        stop.set()
        try:
            await asyncio.wait_for(task,6)
        finally:
            await core.close_resolvers()
        assert not core.jobs


async def main(out):
    rows=[]
    for _ in range(3):
        with tempfile.TemporaryDirectory(prefix="lf-queue-") as d:
            rows.append(await trial(Path(d)))
    data=dict(runs=rows,scope="real mailbox and offline core, synthetic resolvers; no device")
    out.parent.mkdir(parents=True,exist_ok=True)
    out.write_text(json.dumps(data,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(data))


if __name__=="__main__":
    parse=argparse.ArgumentParser(description=__doc__)
    parse.add_argument("report",type=Path)
    asyncio.run(main(parse.parse_args().report))
