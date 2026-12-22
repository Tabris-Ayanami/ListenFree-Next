"""Trusted synthetic SourceHost integration oracle. Local loopback only."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import json, threading, sys, re
DATA=Path(sys.argv[1]).read_bytes()
LOCK=threading.Lock()
expired_seen=False
class Handler(BaseHTTPRequestHandler):
    def log_message(self,*_): pass
    def respond(self, status, length, extra=None):
        self.send_response(status)
        self.send_header("Content-Length", str(length))
        self.send_header("Connection","close")
        for k,v in (extra or {}).items(): self.send_header(k,v)
        self.end_headers()
    def do_GET(self):
        global expired_seen
        if self.path=="/resolve":
            with LOCK:
                media="fresh.flac" if expired_seen else "expired.flac"
                print("resolver",media,flush=True)
            body=json.dumps({"url":f"http://127.0.0.1:{self.server.server_port}/{media}"}).encode()
            self.respond(200,len(body),{"Content-Type":"application/json"})
            self.wfile.write(body)
        elif self.path=="/expired.flac":
            with LOCK: expired_seen=True
            print("expired_403",flush=True)
            self.respond(403,0)
        elif self.path=="/fresh.flac":
            r=self.headers.get("Range")
            start=0
            end=len(DATA)-1
            if r:
                m=re.fullmatch(r"bytes=(\d+)-(\d*)",r)
                if not m: return self.respond(416,0)
                start=int(m.group(1))
                if m.group(2): end=min(end,int(m.group(2)))
            if start>end: return self.respond(416,0)
            extra={"Content-Type":"audio/flac","Accept-Ranges":"bytes"}
            if r: extra["Content-Range"]=f"bytes {start}-{end}/{len(DATA)}"
            print(f"fresh_range={start}..{end}",flush=True)
            self.respond(206 if r else 200,end-start+1,extra)
            try: self.wfile.write(DATA[start:end+1])
            except (BrokenPipeError, ConnectionResetError): pass
        else: self.respond(404,0)
with ThreadingHTTPServer(("127.0.0.1",int(sys.argv[2])),Handler) as server:
    print("fixture_ready",flush=True)
    server.serve_forever()
