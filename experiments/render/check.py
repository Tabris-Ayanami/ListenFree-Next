from pathlib import Path
import json, math, os, sys
from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parent
out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
url = (root / "index.html").as_uri()

def percentile(xs, q):
    return round(sorted(xs)[math.ceil(len(xs)*q)-1], 2)

with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=os.environ.get("CHROMIUM_BIN"))
    page = browser.new_page(viewport={"width": 1280, "height": 800}, device_scale_factor=1)
    errors = []
    page.on("pageerror", lambda err: errors.append(str(err)))
    page.goto(url)
    assert page.locator(".row").count() < 25
    assert page.locator(".right button").all_text_contents() == ["收藏","模式","队列","音量","收起"]
    page.locator("#list").evaluate("(el) => el.scrollTop=719900")
    page.wait_for_function("document.querySelector('#rows').innerText.includes('09999')")
    page.locator("#list").evaluate("(el) => el.scrollTop=2400")
    page.locator("#cover").click()
    page.wait_for_function("probe.progress() > .1 && probe.progress() < .6")
    before, after = page.evaluate("() => {const a=probe.progress(); document.querySelector('#cover').click(); return [a,probe.progress()];}")
    assert 0 < before < 1 and abs(before-after) < .01
    page.wait_for_function("probe.progress() === 0")
    page.locator("#mode").hover();page.mouse.down()
    page.wait_for_function("probe.mode() === 'endless'")
    page.mouse.up()
    page.locator("#volume-button").hover()
    assert page.locator("#volume").is_visible()
    page.screenshot(path=str(out / "island.jpg"), type="jpeg", quality=83)
    page.locator("#volume-button").click()
    assert page.input_value("#volume") == "0"
    page.locator("#volume-button").click()
    assert page.input_value("#volume") == "62"
    page.locator("#seek").evaluate("(x) => {x.value=71; x.dispatchEvent(new Event('input'));}")
    assert page.evaluate("probe.seek()") == 27
    page.locator("#seek").dispatch_event("change")
    assert page.evaluate("probe.seek()") == 71
    page.locator("#cover").click()
    page.wait_for_function("probe.progress() === 1")
    page.evaluate("probe.highlights(9)")
    assert page.locator("#lyric .on").count() == 9
    page.screenshot(path=str(out / "detail.jpg"), type="jpeg", quality=83)
    data = []
    for variant in ["glass","flat","flat","glass","glass","flat"]:
        page.goto(url + "?material=" + variant)
        page.evaluate("probe.workload(36)")
        xs = page.evaluate("probe.workload(120)")
        data.append(dict(variant=variant,n=len(xs),p50_ms=percentile(xs,.5),p95_ms=percentile(xs,.95),max_ms=round(max(xs),2)))
    assert not errors, errors
    report = {"browser":browser.version, "viewport_css":[1280,800], "test":"headless Linux rAF, not GPU or display timing", "runs":data}
    (out/"report.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(report))
    browser.close()
