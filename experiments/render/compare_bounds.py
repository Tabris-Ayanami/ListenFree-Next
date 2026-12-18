"""A/B of browser filter bounds. No hardware timing or quality-equivalence claim."""
from io import BytesIO
import json
import math
import os
from pathlib import Path
import sys

from PIL import Image, ImageChops, ImageStat
from playwright.sync_api import sync_playwright

URL = Path(__file__).with_name("index.html").resolve().as_uri()
OUT = Path(sys.argv[1])
OUT.mkdir(parents=True, exist_ok=True)


def quantile(data, q):
    return round(sorted(data)[math.ceil(len(data)*q)-1], 2)


def load(page, variant):
    page.goto(f"{URL}?material={variant}")
    page.wait_for_function("window.probe")
    assert page.locator("#island").evaluate("(el) => getComputedStyle(el).backdropFilter") == "blur(18px) saturate(1.43)"


with sync_playwright() as p:
    b = p.chromium.launch(executable_path=os.environ.get("CHROMIUM_BIN"))
    page = b.new_page(viewport={"width":1280,"height":800}, device_scale_factor=1)
    errors = []
    page.on("pageerror", lambda err: errors.append(str(err)))
    runs = []
    for i, variant in enumerate(("glass","bounded","bounded","glass","glass","bounded")):
        load(page, variant)
        page.evaluate("() => Promise.race([probe.workload(36),new Promise((_,reject)=>setTimeout(()=>reject('warmup timed out'),30000))])")
        data = page.evaluate("() => Promise.race([probe.workload(120),new Promise((_,reject)=>setTimeout(()=>reject('measure timed out'),45000))])")
        assert len(data) == 120
        runs.append(dict(variant=variant,n=len(data),p50_ms=quantile(data,.5),p95_ms=quantile(data,.95),max_ms=round(max(data),2)))
        print(i+1, runs[-1], flush=True)

    differences = []
    for point in (0, .5, 1):
        images, rects = [], []
        for variant in ("glass","bounded"):
            load(page, variant)
            page.evaluate("(q) => probe.snapshot(q)", point)
            rects.append(page.locator("#island").bounding_box())
            im = Image.open(BytesIO(page.screenshot())).convert("RGB")
            images.append(im)
        delta = max(abs(rects[0][k]-rects[1][k]) for k in rects[0])
        assert delta < 0.1, (point, rects)
        diff = ImageChops.difference(*images)
        largest = ImageChops.lighter(ImageChops.lighter(*diff.split()[:2]), diff.split()[2])
        fraction = sum(largest.histogram()[11:])/(diff.width*diff.height)
        differences.append(dict(expansion=point,max_bounds_delta_css_px=round(delta,3),
                                mean_abs_rgb=round(sum(ImageStat.Stat(diff).mean)/3,3),
                                pixel_fraction_any_channel_gt10=round(fraction,5)))
        if point == .5:
            montage = Image.new("RGB",(1280,400))
            for idx, im in enumerate(images):
                montage.paste(im.resize((640,400)),(idx*640,0))
            montage.save(OUT/"midpoint.jpg",quality=72,optimize=True)
    # Recheck the new path rather than relying on the old default variant.
    load(page,"bounded")
    page.locator("#cover").click()
    page.wait_for_function("probe.progress() > .1 && probe.progress() < .8")
    a1,a2 = page.evaluate("() => {const a=probe.progress();document.querySelector('#cover').click();return [a,probe.progress()];}")
    assert abs(a1-a2) < .01
    page.wait_for_function("probe.progress()===0")
    assert not errors, errors
    report = dict(browser=b.version,viewport_css=[1280,800],tick="Linux headless requestAnimationFrame (not GPU/display)",runs=runs,pixel_differences=differences,reverse_continuity="pass")
    (OUT/"bounds-report.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(report),flush=True)
    b.close()
