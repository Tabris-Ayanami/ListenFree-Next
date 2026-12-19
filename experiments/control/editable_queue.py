"""Experimental queue-tail editing using the same versioned core and mailbox."""
import asyncio

from core import Core
from prefetch_contract import NextResult


class EditableCore(Core):
    MAX_TAIL = 16
    MAX_PCM_BYTES = 64 * 1024
    MAX_PENDING_JOBS = 8

    def __init__(self, first, sink, resolve, allowed):
        super().__init__([],sink,[first])
        self.tracks[0]=("A",first)
        self.resolve = resolve
        self.allowed = frozenset(allowed)
        self.tail = []
        self.gate = NextResult(self.session)
        self.jobs = set()
        self.played_order = ["A"]

    def snapshot(self):
        return dict(super().snapshot(),tail=list(self.tail),stale_results=self.gate.dropped)

    def request(self,msg):
        if not isinstance(msg,dict) or msg.get("op")!="replace_tail":
            return super().request(msg)
        if type(msg.get("v")) is not int or msg["v"]!=1:
            return dict(ok=False,error="bad_protocol")
        if not self.matches(msg):
            return dict(ok=False,error="stale",snapshot=self.snapshot())
        if self.state in ("ended","error"):
            return dict(ok=False,error=self.state,snapshot=self.snapshot())
        tail = msg.get("tail")
        if (not isinstance(tail,list) or len(tail)>self.MAX_TAIL or
                not all(isinstance(t,str) and t in self.allowed for t in tail) or
                len(set(tail)) != len(tail) or self.snapshot()["item"] in tail):
            return dict(ok=False,error="bad_tail",snapshot=self.snapshot())
        if tail and len(self.jobs)>=self.MAX_PENDING_JOBS:
            return dict(ok=False,error="busy",snapshot=self.snapshot())
        self.tail=tail[:]
        self.queue_version+=1
        self.revision+=1
        self.gate.invalidate()
        self.start_next()
        return dict(ok=True,snapshot=self.snapshot())

    def bind_resolver(self, ticket):
        return lambda: self.resolve(ticket)

    def start_next(self):
        if not self.tail or self.gate.current is not None:
            return
        if len(self.jobs)>=self.MAX_PENDING_JOBS:
            return
        ticket = self.gate.request(self.tail[0])
        resolve = self.bind_resolver(ticket)

        async def job():
            try:
                data = await asyncio.wait_for(resolve(),5)
                if type(data) is not bytes or not data or len(data)%2 or len(data)>self.MAX_PCM_BYTES:
                    raise ValueError("invalid PCM fixture")
                self.gate.resolve(ticket,("ok",data))
            except (TimeoutError,OSError,ValueError):
                self.gate.resolve(ticket,("error","prefetch_failed"))
        task = asyncio.create_task(job())
        self.jobs.add(task)
        task.add_done_callback(self.jobs.discard)

    async def close_resolvers(self):
        jobs=list(self.jobs)
        for j in jobs:
            j.cancel()
        if jobs:
            await asyncio.gather(*jobs,return_exceptions=True)

    def refill(self,waiting_tick=True):
        if not self.tail:
            return super().refill(waiting_tick)
        self.start_next()
        result=self.gate.take(self.gate.current)
        if result is None:
            if waiting_tick:
                self.waiting_ticks+=1
                self.buffering=True
            return False
        status,payload=result
        if status=="error":
            self.state="error"
            self.failure=payload
            self.buffering=False
            self.revision+=1
            return False
        item=self.tail.pop(0)
        # Only keep the frame buffer for the active item (A is already emitted).
        self.tracks=[(item,payload)]
        self.index=0
        self.buffering=False
        self.revision+=1
        self.played_order.append(item)
        self.start_next()
        return True
