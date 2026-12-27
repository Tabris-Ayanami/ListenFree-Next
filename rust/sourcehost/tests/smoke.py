"""Black-box real child process and real loopback HTTP broker regression.
No service accounts, personal scripts/music, external network, or fake HTTP.
"""
import base64
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time
from urllib.parse import urlsplit
from urllib.error import HTTPError
from urllib.request import Request, build_opener, HTTPRedirectHandler

BIN = str(Path(sys.argv[1]).resolve())
MODE = sys.argv[2:]
assert MODE in ([], ["--sandboxed"]), "unknown smoke mode"
seen = []

class Server(BaseHTTPRequestHandler):
    def do_GET(self):
        seen.append((self.path, self.headers.get("X-LF-Test")))
        body = json.dumps({"url": f"http://127.0.0.1:{self.server.server_port}/synthetic.flac"}).encode()
        self.send_response(403 if self.path == "/forbidden" else 200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass

class Child:
    def __init__(self):
        self.p = subprocess.Popen([BIN, *MODE], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.events = queue.Queue()
        def reader():
            for line in self.p.stdout:
                self.events.put(json.loads(line))
            self.events.put(None)
        threading.Thread(target=reader, daemon=True).start()
        hello = self.get()
        assert hello["type"] == "hello"
        assert hello["isolation"] == ("windows-lpac-job" if MODE else "trusted-fixture")

    def get(self):
        return self.events.get(timeout=5)

    def command(self, value):
        self.p.stdin.write(json.dumps(value, ensure_ascii=False).encode()+b"\n")
        self.p.stdin.flush()
        results = []
        while True:
            item = self.get()
            if item is None: raise AssertionError("child exited without terminal event")
            if item["type"] == "idle": return results
            results.append(item)
            if item["type"] == "fatal": return results

    def close(self, expect=0):
        if self.p.poll() is None:
            if expect == 0:
                self.p.stdin.write(b'{"type":"shutdown"}\n'); self.p.stdin.flush()
        assert self.p.wait(timeout=5) == expect
        assert self.p.stderr.read() == b""

def event(source="kw", action="musicUrl", quality="flac", **info):
    return {"source":source,"action":action,"info":{"type":quality,"musicInfo":info}}

def resolve_http(child, req, base):
    # A deliberately strict broker: exact test loopback origin only, no redirect
    # or user-defined real destination. A full app broker must validate all URLs.
    u = urlsplit(req["url"])
    assert u.scheme=="http" and u.netloc==urlsplit(base).netloc
    class NoRedirect(HTTPRedirectHandler):
        def redirect_request(self, *_args, **_kwargs):
            return None
    opener=build_opener(NoRedirect)
    try:
        response=opener.open(Request(req["url"],headers=req["options"].get("headers",{})),timeout=2)
    except HTTPError as err:
        response=err
    with response:
        raw=response.read(65536)
        packet={"response":{"statusCode":response.status,"headers":dict(response.headers),
                             "rawBase64":base64.b64encode(raw).decode()},
                "body":json.loads(raw)}
    return child.command({"type":"http_response","id":req["id"],"packet":packet})

with ThreadingHTTPServer(("127.0.0.1",0),Server) as server, ExitStack() as cleanup:
    # Stop select() before closing its socket, including on assertion failures.
    listener = threading.Thread(target=server.serve_forever, daemon=True)
    listener.start()
    cleanup.callback(listener.join)
    cleanup.callback(server.shutdown)
    base=f"http://127.0.0.1:{server.server_port}"
    script = r"""
/** @name Synthetic LX
 * @version 1.0.0
 */
const {EVENT_NAMES,on,send,request,utils}=globalThis.lx;
if (typeof require !== "undefined" || typeof process !== "undefined" ||
    typeof std !== "undefined" || typeof os !== "undefined" ||
    typeof fetch !== "undefined") throw Error("unexpected system API");
if(lx.env!=="desktop" || lx.currentScriptInfo.name!=="Synthetic LX" || lx.currentScriptInfo.version!=="1.0.0" || !lx.currentScriptInfo.rawScript.includes("@name Synthetic LX")) throw Error("script metadata");
if (utils.buffer.bufToString(utils.buffer.from("音"),"utf8")!=="音") throw Error("buffer");
if (new URL("track.flac", BASE+"/").toString()!==BASE+"/track.flac") throw Error("url");
on(EVENT_NAMES.request, ({source,action,info}) => {
    if (action==="lyric") return Promise.resolve({lyric:"[00:00.000]合成"});
    if (action==="pic") return Promise.resolve("file:///not-allowed");
    if (info.musicInfo.mode==="reject") return Promise.reject(Error("SECRET_SENTINEL"));
    return new Promise((resolve,reject)=>{
        const cancelled=setTimeout(()=>{throw Error("cancelled timer fired")},100);
        clearTimeout(cancelled);
        setTimeout(()=>{
            request(BASE+(info.musicInfo.mode==="status"?"/forbidden":"/resolve"), {headers:{"X-LF-Test":info.type}}, (err,resp,body)=>{
                if(err) return reject(err);
                if(resp.body!==body || !Buffer.isBuffer(resp.raw)) return reject(Error("bad body"));
                if(info.musicInfo.mode==="status" && resp.statusCode!==403) return reject(Error("bad status"));
                resolve(body.url);
            });
        },5);
    });
});
Promise.resolve().then(()=>send(EVENT_NAMES.inited, {sources:{
    ...Object.fromEntries(["kw","kg","tx","wy","mg"].map(source=>[source,{name:"Synthetic",type:"music",actions:["musicUrl"],qualitys:["128k","320k","flac","flac24bit"]}])),
    local:{name:"Local",type:"music",actions:["musicUrl","lyric","pic"],qualitys:[]}
}}));
""".replace("BASE",json.dumps(base))
    c=Child()
    init=c.command({"type":"load","script":script})
    assert init[0]["type"]=="initialized"
    assert c.command({"type":"call","id":"bad","event":event(quality="bogus")})==[{"type":"error","id":"bad","code":"unsupported_quality"}]
    for source in ["kw","kg","tx","wy","mg"]:
      for quality in ["128k","320k","flac","flac24bit"]:
        out=c.command({"type":"call","id":quality,"event":event(source,quality=quality)})
        assert [p["type"] for p in out]==["timer_set","timer_cancel","timer_set"]
        assert c.command({"type":"timer_fire","id":out[0]["id"]})==[]
        req=c.command({"type":"timer_fire","id":out[2]["id"]})[0]
        assert req["type"]=="http_request"
        # Unknown stale response cannot settle this operation.
        assert c.command({"type":"http_response","id":"h999999","packet":{}})==[]
        result=resolve_http(c,req,base)
        assert result==[{"type":"result","id":quality,"value":base+"/synthetic.flac"}]
    assert seen==[("/resolve",q) for _ in range(5) for q in ["128k","320k","flac","flac24bit"]]
    out=c.command({"type":"call","id":"http403","event":event(mode="status")})
    req=c.command({"type":"timer_fire","id":out[2]["id"]})[0]
    assert resolve_http(c,req,base)==[{"type":"result","id":"http403","value":base+"/synthetic.flac"}]
    out=c.command({"type":"call","id":"transport-error","event":event()})
    req=c.command({"type":"timer_fire","id":out[2]["id"]})[0]
    assert c.command({"type":"http_response","id":req["id"],"error":True})==[{"type":"error","id":"transport-error","code":"script_rejected"}]
    assert c.command({"type":"call","id":"lyric","event":event("local","lyric",None)})==[{"type":"result","id":"lyric","value":{"lyric":"[00:00.000]合成"}}]
    assert c.command({"type":"call","id":"pic","event":event("local","pic",None)})==[{"type":"error","id":"pic","code":"invalid_source_result"}]
    assert c.command({"type":"call","id":"rejected","event":event(mode="reject")})==[{"type":"error","id":"rejected","code":"script_rejected"}]
    out=c.command({"type":"call","id":"cancel","event":event()})
    req=c.command({"type":"timer_fire","id":out[2]["id"]})[0]
    result=c.command({"type":"cancel","id":"cancel"})
    assert result==[{"type":"http_cancel","id":req["id"]},{"type":"error","id":"cancel","code":"cancelled"}]
    assert c.command({"type":"http_response","id":req["id"],"packet":{}})==[{"type":"fatal","code":"host_retired_after_cancel"}]
    c.close(expect=1)
    assert len(seen)==21

    # The reference LX runtime drains all promise jobs before treating a
    # callback exception as terminal. Direct and chained settlements win;
    # genuinely unsettled failures still reject the exact active request.
    script=r"""
    const {request,on,send,EVENT_NAMES}=lx;
    setTimeout(()=>{request(BASE+"/background",{},(err,r,b)=>{
        // This continuation is still unowned, even when delivered while a
        // different song is resolving. Throwing must not reject that song.
        Promise.resolve().then(()=>setTimeout(()=>{throw Error('SECRET_SENTINEL')},5));
    });},1);
    on(EVENT_NAMES.request,({info})=>new Promise(resolve=>{
      const mode=info.musicInfo.mode;
      const settled=()=>{Promise.resolve(BASE+"/synthetic.flac").then(x=>x).then(resolve);throw Error('SECRET_SENTINEL')};
      if(mode==="http") request(BASE+"/resolve",{},settled);
      else if(mode==="unsettled") setTimeout(()=>{throw Error('SECRET_SENTINEL')},5);
      else if(mode==="bounded") setTimeout(()=>{while(true){}},5);
      else setTimeout(settled,5);
    }));
    send(EVENT_NAMES.inited,{sources:{kw:{name:"Synthetic",type:"music",actions:["musicUrl"],qualitys:["flac"]}}});
    """.replace("BASE",json.dumps(base))
    c=Child();init=c.command({"type":"load","script":script})
    background=next(p for p in init if p["type"]=="timer_set")
    assert any(p["type"]=="initialized" for p in init)
    song=c.command({"type":"call","id":"timer-ok","event":event(mode="timer")})[0]
    bgreq=c.command({"type":"timer_fire","id":background["id"]})[0]
    assert bgreq["type"]=="http_request" and bgreq["url"]==base+"/background"
    result=c.command({"type":"timer_fire","id":song["id"]})
    assert result==[{"type":"result","id":"timer-ok","value":base+"/synthetic.flac"}],result
    # Background HTTP must NOT have been cancelled by settling timer-ok.
    req=c.command({"type":"call","id":"http-ok","event":event(mode="http")})[0]
    bg=resolve_http(c,bgreq,base)
    assert len(bg)==1 and bg[0]["type"]=="timer_set",bg
    assert c.command({"type":"timer_fire","id":bg[0]["id"]})==[]
    assert resolve_http(c,req,base)==[{"type":"result","id":"http-ok","value":base+"/synthetic.flac"}]
    timer=c.command({"type":"call","id":"unsettled","event":event(mode="unsettled")})[0]
    assert c.command({"type":"timer_fire","id":timer["id"]})==[{"type":"error","id":"unsettled","code":"script_rejected"}]
    timer=c.command({"type":"call","id":"again","event":event(mode="timer")})[0]
    assert c.command({"type":"timer_fire","id":timer["id"]})==[{"type":"result","id":"again","value":base+"/synthetic.flac"}]
    timer=c.command({"type":"call","id":"bounded","event":event(mode="bounded")})[0]
    start=time.monotonic();assert c.command({"type":"timer_fire","id":timer["id"]})==[{"type":"fatal","code":"script_execution_failed"}]
    assert time.monotonic()-start<4;c.close(expect=1)

    c=Child();out=c.command({"type":"load","script":"setTimeout(()=>{throw Error('SECRET_SENTINEL')},5);"})
    assert len(out)==1 and out[0]["type"]=="timer_set"
    assert c.command({"type":"timer_fire","id":out[0]["id"]})==[{"type":"fatal","code":"script_execution_failed"}]
    c.close(expect=1)

for script in ["lx.send(lx.EVENT_NAMES.inited,{sources:{}}); throw Error('SECRET_SENTINEL')", "while(true){}", "const x=[]; while(true) x.push(new Array(1000000).fill(1))", "throw Error('SECRET_SENTINEL')", "Promise.resolve().then(function again(){Promise.resolve().then(again)})"]:
    c=Child(); start=time.monotonic()
    output=c.command({"type":"load","script":script})
    assert output==[{"type":"fatal","code":"script_execution_failed"}],output
    assert time.monotonic()-start<4
    c.close(expect=1)
c=Child()
try:
    c.p.stdin.write(b"x"*(2*1024*1024+1)+b"\n")
    c.p.stdin.flush()
except BrokenPipeError:
    pass
assert c.get()=={"type":"fatal","code":"frame_limit"}
c.close(expect=1)
print("Actual QuickJS child: loopback HTTP/20 source-quality combinations, status vs transport failure, Promise, timers, Buffer, URL, lyrics, invalid scheme, cancellation, stale response, settled-callback/background ownership, pre-init failure, execution/heap/job limits and redaction passed")
