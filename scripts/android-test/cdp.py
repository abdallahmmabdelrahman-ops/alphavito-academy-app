"""TEST BRANCH ONLY. Asks the app's own web view what happened to its request to the academy."""
import json, subprocess, time, urllib.request, websocket
def sh(c): return subprocess.run(["adb", "shell", c], capture_output=True, timeout=90).stdout.decode("utf-8", "replace").strip()
print(subprocess.run(["adb", "install", "-g", "diag.apk"], capture_output=True).stdout.decode()[-100:])
sh("monkey -p com.alphavito.academy -c android.intent.category.LAUNCHER 1"); time.sleep(45)
pid = sh("pidof com.alphavito.academy"); print("pid", pid, sh("cat /proc/net/unix | grep devtools"))
subprocess.run(["adb", "forward", "tcp:9222", f"localabstract:webview_devtools_remote_{pid}"])
print(urllib.request.urlopen("http://127.0.0.1:9222/json/version").read().decode())
t = json.load(urllib.request.urlopen("http://127.0.0.1:9222/json"))[0]; print("DIAG page", t["url"])
w = websocket.create_connection(t["webSocketDebuggerUrl"], suppress_origin=True, timeout=20)
for i, m in enumerate(["Network.enable", "Log.enable", "Runtime.enable"]): w.send(json.dumps({"id": i, "method": m}))
js = '''(async()=>{const o=[navigator.userAgent, location.href, navigator.userAgentData?JSON.stringify(navigator.userAgentData.brands):""];
for (const [u,p] of [["https://academy.alphavito.com/app/challenge",{method:"POST",body:"{}",cache:"no-store"}],["https://academy.alphavito.com/app/challenge",{method:"POST",body:"{}",mode:"no-cors"}],["https://example.com/",{mode:"no-cors"}]])
 { try { const r=await fetch(u,p); o.push(u+" -> "+r.type+" "+r.status); } catch(e) { o.push(u+" -> "+e); } } return o.join("\\n"); })()'''
w.send(json.dumps({"id": 9, "method": "Runtime.evaluate", "params": {"expression": js, "awaitPromise": True, "returnByValue": True}}))
e = time.time() + 40
while time.time() < e:
    try: m = json.loads(w.recv())
    except Exception as x: print("end", x); break
    k = m.get("method", ""); p = m.get("params", {})
    if m.get("id") == 9: print("DIAG answer", json.dumps(m.get("result"))[:1500])
    elif k in ("Network.loadingFailed", "Log.entryAdded", "Runtime.consoleAPICalled"): print("DIAG", k, json.dumps(p)[:900])
    elif k == "Network.responseReceived": r = p["response"]; print("DIAG", k, r["url"], r["status"], r.get("protocol"), json.dumps(r["headers"])[:900])
    elif k == "Network.responseReceivedExtraInfo": print("DIAG", k, p.get("statusCode"), json.dumps(p["headers"])[:900], p.get("blockedCookies"))
    elif k == "Network.requestWillBeSent": print("DIAG", k, p["request"]["method"], p["request"]["url"], json.dumps(p["request"]["headers"])[:500])
