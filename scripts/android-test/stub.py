"""TEST BRANCH ONLY. A stand-in academy: the same addresses and answers the app and the exam page use, made-up content."""
import json, os, sys
# AUTO=1: the pages press their own buttons (for Windows, where nothing taps them).
AUTO = os.environ.get("AUTO")
def auto(ms): return "<script>setTimeout(function(){document.querySelector('button').click()},%d)</script>" % ms if AUTO else ""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
TOP = '<!doctype html><meta name=viewport content="width=device-width,initial-scale=1"><style>body{font:20px sans-serif;margin:0;background:#fff}header{background:#1b1b1e;color:#fff;padding:20px}button{font-size:22px;padding:18px;margin:20px;background:#ff4500;border:0}</style>'
class H(BaseHTTPRequestHandler):
    done = False
    def log_message(self, *a): pass
    def out(self, code, body, typ="text/html; charset=utf-8", **h):
        b = body.encode(); self.send_response(code); self.send_header("Content-Type", typ); self.send_header("Content-Length", str(len(b))); self.send_header("Access-Control-Allow-Origin", "*"); self.send_header("Cache-Control", "no-store")
        for k, v in h.items(): self.send_header(k, v)
        self.end_headers(); self.wfile.write(b)
    def note(self, t): print("STUB", self.command, self.path, t, flush=True)
    def do_GET(self):
        p = self.path.split("?")[0]; self.note("")
        if p == "/app/start": return self.out(303, "", Location="/")
        if p == "/": return self.out(200, TOP + "<header>HOME PAGE</header><form method=post action=/exam/start><button>START EXAM</button></form>" + ("" if H.done else auto(8000)))
        if p == "/exam": return self.out(200, TOP + "<header>EXAM PAPER</header><p>Question one</p><form id=f><button>HAND IN</button></form><script>document.getElementById('f').onsubmit=function(e){e.preventDefault();fetch('/exam/submit',{method:'POST'}).then(function(){location.replace('/result')})}</script>" + auto(20000))
        if p == "/result": H.done = True
        if p == "/result": return self.out(200, TOP + "<header>RESULT PAGE</header><a href=/><button>BACK HOME</button></a>")
        self.out(404, "no")
    def do_POST(self):
        b = self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode("utf-8", "replace"); p = self.path.split("?")[0]; self.note(b[:200] if p != "/app/hello" else "ver " + str(json.loads(b).get("ver")) + " store " + str(json.loads(b).get("store")) + " siglen " + str(len(json.loads(b).get("sig", ""))))
        if p == "/app/challenge": return self.out(200, json.dumps({"ok": True, "c": "a" * 32 + "~1~" + "b" * 64}), "application/json")
        if p == "/app/hello": return self.out(200, json.dumps({"ok": True, "start": "http://" + os.environ.get("HOST", "10.0.2.2") + ":8787/app/start?n=1"}), "application/json")
        if p == "/exam/start": return self.out(303, "", Location="/exam")
        self.out(200, "{}", "application/json")
ThreadingHTTPServer(("0.0.0.0", 8787), H).serve_forever()
