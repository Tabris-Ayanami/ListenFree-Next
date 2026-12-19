"""Separate stationary-island scrolling from expansion over stationary content."""
import base64
from io import BytesIO
import json
import math
import os
from pathlib import Path
import sys
from time import perf_counter

from PIL import Image, ImageChops, ImageEnhance, ImageFilter
from playwright.sync_api import sync_playwright

URL = Path(__file__).with_name("index.html").resolve().as_uri()
OUT = Path(sys.argv[1])
OUT.mkdir(parents=True, exist_ok=True)


def q(xs, quantile):
    return round(sorted(xs)[math.ceil(quantile * len(xs)) - 1], 2)


def open_scene(page, material):
    page.goto(f"{URL}?material={material}")
    page.evaluate("probe.snapshot(0)")
    page.evaluate("() => new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))")


def install(page):
    start = perf_counter()
    key = page.evaluate("probe.sceneKey()")
    hide = page.add_style_tag(content="#island,#controls,#detail {visibility:hidden!important}")
    im = Image.open(BytesIO(page.screenshot(animations="disabled"))).convert("RGB")
    hide.evaluate("el => el.remove()")
    im = im.resize((im.width//2, im.height//2), Image.Resampling.LANCZOS)
    im = ImageEnhance.Color(im.filter(ImageFilter.GaussianBlur(9))).enhance(1.43)
    data = BytesIO()
    im.save(data, format="PNG")
    uri = "data:image/png;base64," + base64.b64encode(data.getvalue()).decode()
    assert page.evaluate("([d,k])=>probe.installCache(d,k)", [uri, key])
    return round((perf_counter()-start)*1000,1)


def draw(page, n, profile):
    return page.evaluate("""([n,profile])=>Promise.race([probe.workload(n,profile),
        new Promise((_,reject)=>setTimeout(()=>reject('frame sample timed out'),35000))])""", [n,profile])


with sync_playwright() as p:
    b = p.chromium.launch(executable_path=os.environ.get("CHROMIUM_BIN"))
    page = b.new_page(viewport=dict(width=1280,height=800),device_scale_factor=1)
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    runs = []
    for iteration in range(3):
        pairs = [("scroll","live"),("scroll","flat"),("expand","live"),("expand","cached")]
        if iteration % 2:
            pairs = list(reversed(pairs))
        for profile, variant in pairs:
            open_scene(page, "flat" if variant=="flat" else "glass")
            setup = install(page) if variant=="cached" else None
            draw(page,24,profile)
            deltas = draw(page,90,profile)
            assert len(deltas)==90
            assert page.evaluate("probe.cacheActive()") == (variant=="cached")
            row = dict(profile=profile,variant=variant,n=90,p50_ms=q(deltas,.5),p95_ms=q(deltas,.95),
                       max_ms=round(max(deltas),2),offline_cache_setup_ms=setup)
            runs.append(row)
            print(row,flush=True)
    images = []
    for variant in ("live","cached"):
        open_scene(page,"glass")
        if variant=="cached":
            install(page)
        page.evaluate("probe.snapshot(.5)")
        images.append(Image.open(BytesIO(page.screenshot())).convert("RGB"))
    diff = ImageChops.difference(*images)
    d1,d2,d3=diff.split()
    dmax=ImageChops.lighter(ImageChops.lighter(d1,d2),d3)
    pct = round(100*sum(dmax.histogram()[11:])/(diff.width*diff.height),3)
    pair = Image.new("RGB",(1280,400))
    for i, im in enumerate(images):
        pair.paste(im.resize((640,400)),(i*640,0))
    pair.save(OUT/"cache-compare.jpg",quality=72,optimize=True)
    page.locator("#list").evaluate("x=>x.scrollTop+=72")
    page.wait_for_function("!probe.cacheActive()")
    assert page.locator("#island").evaluate("x=>getComputedStyle(x).backdropFilter.startsWith('blur')"), "Scroll must restore live blur"
    open_scene(page,"glass");install(page)
    page.set_viewport_size({"width":1200,"height":800})
    page.wait_for_function("!probe.cacheActive()")
    assert not errors, errors
    report = dict(browser=b.version,viewport_css=[1280,800],runs=runs,
                  midpoint_percent_any_channel_over_10=pct,scroll_and_resize_invalidation="pass",
                  scope="Linux headless rAF; cached bitmap precomputed by screenshot and Pillow, not shipping pipeline")
    (OUT/"cache-report.json").write_text(json.dumps(report,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    b.close()
