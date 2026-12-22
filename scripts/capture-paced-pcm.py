"""Rate-limited synthetic ALSA file FIFO drain; not a hardware performance test."""
import sys,time, pathlib
fifo=pathlib.Path(sys.argv[1]); out=pathlib.Path(sys.argv[2])
rate=48000*2*4
maximum=rate*60
with fifo.open('rb',buffering=0) as r,out.open('wb') as w:
    start=time.monotonic()
    total=0
    while total<maximum:
        data=r.read(min(3072,maximum-total))
        if not data:break
        w.write(data);total+=len(data)
        delay=start+total/rate-time.monotonic()
        if delay>0:time.sleep(delay)
    w.flush()
    print(f"captured_bytes={total}",flush=True)
