from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit
import sys
data=Path(sys.argv[1]).read_bytes()
class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if urlsplit(self.path).path != "/track.flac":
            self.send_error(404); return
        offset=0
        raw=self.headers.get("Range")
        if raw:
            if not raw.startswith("bytes=") or not raw.endswith("-"):
                self.send_error(416); return
            try:
                offset=int(raw[6:-1])
            except ValueError:
                self.send_error(416); return
        if offset<0 or offset>=len(data):
            self.send_error(416); return
        print(f"range_start={offset}",flush=True)
        self.send_response(206 if raw else 200)
        self.send_header("Content-Type","audio/flac")
        self.send_header("Accept-Ranges","bytes")
        if raw: self.send_header("Content-Range",f"bytes {offset}-{len(data)-1}/{len(data)}")
        self.send_header("Content-Length",str(len(data)-offset))
        self.end_headers()
        try: self.wfile.write(data[offset:])
        except (BrokenPipeError,ConnectionResetError): pass
    def log_message(self,*args): pass
ThreadingHTTPServer(("127.0.0.1", int(sys.argv[2])), Handler).serve_forever()
