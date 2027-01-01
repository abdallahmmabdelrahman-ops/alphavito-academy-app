"""TEST BRANCH ONLY. Drives the app in an emulator like a person: reads the screen, taps, checks. Pictures go to the log."""
import base64, io, re, subprocess, sys, time, xml.etree.ElementTree as ET
from PIL import Image
PKG = "com.alphavito.academy"; bad = []
def sh(*a, t=90): 
    try: return subprocess.run(["adb", *a], capture_output=True, timeout=t).stdout
    except subprocess.TimeoutExpired: return b""
def s(c, t=90): return sh("shell", c, t=t).decode("utf-8", "replace")
def nodes():
    for _ in range(4):
        s("rm -f /sdcard/w.xml; uiautomator dump /sdcard/w.xml"); x = s("cat /sdcard/w.xml")
        try:
            out = []
            for n in ET.fromstring(x[x.index("<?xml"):]).iter("node"):
                b = list(map(int, re.findall(r"-?\d+", n.get("bounds", "[0,0][0,0]")))); tx = (n.get("text") or n.get("content-desc") or "").strip()
                if tx: out.append((tx, (b[0] + b[2]) // 2, (b[1] + b[3]) // 2, n.get("package")))
            return out
        except Exception: time.sleep(1.5)
    return []
def text(): return " | ".join(n[0] for n in nodes())
def wait(rx, sec=60):
    e = time.time() + sec; t = ""
    while time.time() < e:
        t = text()
        if re.search(rx, t): return t
        time.sleep(1)
    print("   last screen:", t[:600]); return ""
seen = {}
def tap(rx):
    for n in nodes():
        if re.search(rx, n[0]): seen[rx] = (n[1], n[2]); s(f"input tap {n[1]} {n[2]}"); time.sleep(1.5); return n[0]
    return ""
def shot(name, w=360):
    raw = sh("exec-out", "screencap", "-p"); 
    try: im = Image.open(io.BytesIO(raw)).convert("RGB")
    except Exception: print("PIC-NONE", name, len(raw), flush=True); return None
    im2 = im.resize((w, im.height * w // im.width)); f = io.BytesIO(); im2.save(f, "JPEG", quality=70); b = base64.b64encode(f.getvalue()).decode()
    print("PIC-BEGIN", name); [print("PIC", b[i:i + 2000]) for i in range(0, len(b), 2000)]; print("PIC-END", flush=True); return im
def black(im):
    w, h = im.size; c = im.crop((0, h // 8, w, h * 7 // 8)).resize((40, 60)); return max(max(p) for p in c.getdata()) < 12
def secure(im): return im is None or black(im)  # some Android versions refuse the picture instead of blackening it
def bars():  # is the status bar showing?
    d = s("dumpsys window"); m = re.findall(r"[^\n]*(?:type=statusBars|ITYPE_STATUS_BAR)[^\n]*?[vV]isible=(\w+)[^\n]*", d)
    print("   bars:", m[:8])
    if m: return "true" in m
    d = s("dumpsys window windows"); i = d.find("StatusBar}"); return "isOnScreen=true" in d[i:i + 6000] or "isVisible=true" in d[i:i + 6000]
def ck(name, ok, note=""):
    print("CHECK", "PASS" if ok else "FAIL", name, note, flush=True)
    if not ok: bad.append(name)
def pinned(): return "LOCK_TASK_MODE_PINNED" in s("dumpsys activity activities | grep -i mLockTaskModeState") or "mLockTaskModeState=PINNED" in s("dumpsys activity activities")
def accept():  # Android's own "pin this app?" question sits in its own window, which the screen reader above cannot see
    d = s("dumpsys window windows"); print("   pin question on screen:", bool(re.search(r"ScreenPinning", d)))
    w, h = map(int, re.findall(r"(\d+)x(\d+)", s("wm size"))[-1])
    for x in (0.84, 0.76, 0.9):
        for y in range(int(h * 0.955), int(h * 0.62), -int(h * 0.018)):
            if pinned(): print("   accepted at", x, round(y / h, 3)); return "accepted"
            s(f"input tap {int(w * x)} {y}"); time.sleep(0.25)
            if not re.search(r"ScreenPinning", s("dumpsys window windows")): time.sleep(1); return "accepted" if pinned() else "closed without pinning"
    return "not found"
def launch(): s(f"monkey -p {PKG} -c android.intent.category.LAUNCHER 1")
def stop(): s(f"am force-stop {PKG}")
def crashed(): return s("logcat -d -b crash | tail -400")
def ver(): return (re.search(r"versionName=(\S+)", s(f"dumpsys package {PKG}")) or [0, "none"])[1]
def why():  # what the phone's own web view says when the academy cannot be reached
    s("am set-debug-app --persistent com.android.chrome; echo 'chrome --disable-fre --no-first-run --no-default-browser-check' > /data/local/tmp/chrome-command-line")
    for u in ("https://academy.alphavito.com/", "https://example.com/", "https://www.cloudflare.com/"):  # the same web engine, outside the app
        s(f"am start -n com.android.chrome/com.google.android.apps.chrome.Main -a android.intent.action.VIEW -d {u}"); time.sleep(15); print("   CHROME", u, text()[:300]); shot("chrome-" + u.split("/")[2].split(".")[-2])
    print("   WEBVIEW", s("dumpsys webviewupdate | grep -i 'current webview package'").strip())
def trace(tag):  # everything Android wrote about the app going away
    for l in s("logcat -d -b all | grep -E 'F DEBUG|F libc|RustStdout|panick|JNI DETECTED|AndroidRuntime|has died|Killing|am_kill|am_proc_died|am_crash|onRenderProcessGone|crash_dump|tombstone|chromium|lowmemory' | grep -v nativeloader | tail -160").splitlines(): print("   TRACE", tag, l[6:330])
def done():
    c = crashed(); ck("no crash", PKG not in c)
    if PKG in c:
        for l in s("logcat -d -b crash | grep -E 'signal|Abort|Cmdline|#|Exception|at com|Caused|panick'").splitlines()[:60]: print("   CRASH", l[6:300])
        for l in s("logcat -d | grep -i -E 'RustStdout|panick|JNI DETECTED|AndroidRuntime'").splitlines()[-25:]: print("   RUST", l[6:300])
    print("RESULT", "ALL PASS" if not bad else "FAILED: " + ", ".join(bad)); sys.exit(1 if bad else 0)
s("settings put global window_animation_scale 0; settings put global transition_animation_scale 0; settings put secure immersive_mode_confirmations confirmed")
s("settings put global hide_error_dialogs 1")  # no "Pixel Launcher is not responding" over the app
if sys.argv[1] == "upgrade":  # old.apk = the published app, new.apk = the update, both signed for release; the live academy's public page
    print(sh("install", "old.apk", t=300).decode()[-200:]); ck("published app installed", ver() == "1.2.6", ver()); launch(); wait("Sign in|تسجيل", 90); shot("old-open"); stop()
    print(sh("install", "-r", "new.apk", t=300).decode()[-200:]); ck("update installs over it (same key)", ver() == "1.2.7", ver())
    sh("logcat", "-b", "all", "-c"); launch(); [(shot(f"new-start{i}"), time.sleep(0.4)) for i in range(4)]
    t = wait("Sign in", 90); ck("live academy opens in the updated app", bool(t), t[:200]); (None if t else why()); time.sleep(4); shot("new-academy"); stop()
    s("cmd connectivity airplane-mode enable"); time.sleep(4); launch(); t = wait("Could not check", 90); ck("no internet: clear message and Try again", "Try again" in t and "تعذّر" in t, t[:400]); shot("new-offline")
    s("cmd connectivity airplane-mode disable"); time.sleep(12); tap("^Try again"); t = wait("Sign in", 120); ck("Try again recovers when the internet is back", bool(t)); stop()
    s("cmd uimode night yes"); launch(); wait("Sign in", 90); shot("new-dark"); s("cmd uimode night no")
    s("input keyevent HOME"); s("input swipe 500 1800 500 400 200"); time.sleep(3); shot("icon", 480); done()
if sys.argv[1] == "lock":  # test build against stub.py
    print(sh("install", "-g", "test.apk", t=300).decode()[-200:]); sh("logcat", "-b", "all", "-c"); launch()
    t = wait("START EXAM", 90); ck("opens: update check, security key, sign-in answer, home", bool(t), t[:200]); ck("home is not black in a screenshot", not (black(shot("lock-home") or Image.new("RGB", (400, 800)))))
    ck("status bar shows on the home page", bars())
    tap("^START EXAM"); t = wait("emulator", 20); shot("lock-refused"); ck("exam refused in an emulator, in both languages", "cannot be taken in an emulator" in t and "محاكي" in t, t[:200]); tap("(?i)^ok$"); ck("refusal leads back home", bool(wait("START EXAM", 20)) and not pinned()); time.sleep(2); ck("status bar back after a refusal", bars())
    p0 = s(f"pidof {PKG}").strip(); n = 0  # the same walk again and again, looking for a crash
    for n in range(3):
        if not tap("^START EXAM") or not wait("emulator", 20): break
        tap("(?i)^ok$")
        if not wait("START EXAM", 20): break
    p1 = s(f"pidof {PKG}").strip(); ck("three more rounds in and out of the exam page, same process", n == 2 and p0 == p1 and p0 != "", f"rounds {n + 1}, {p0} {p1}")
    if p0 != p1: trace("rounds"); launch(); wait("START EXAM", 60)
    s("settings put global av_test 1")  # from here the test build lets this emulator sit the exam
    for turn in (1, 2):
        ck(f"exam {turn}: start", bool(tap("^START EXAM"))); time.sleep(4); t = text(); print("   after start:", t[:300]); shot(f"lock-pin{turn}"); g = accept(); print("   pin prompt answered with:", g or "(none)"); time.sleep(3)
        t = wait("EXAM PAPER", 30); ck(f"exam {turn}: paper shows, no ERR_CACHE_MISS", bool(t) and "ERR_" not in t, t[:200]); ck(f"exam {turn}: app pinned", pinned()); ck(f"exam {turn}: screenshot is black", secure(shot(f"lock-exam{turn}")))
        ck(f"exam {turn}: status bar hidden", not bars()); s("input keyevent BACK"); time.sleep(1.5); ck(f"exam {turn}: back button does nothing", "EXAM PAPER" in text())
        s("input keyevent HOME"); time.sleep(1.5); ck(f"exam {turn}: home button does nothing while pinned", "EXAM PAPER" in text())
        if turn == 2:
            open("mark", "w").write("x"); print("STUB-MARK leaving now", flush=True); n0 = open("stub.log").read().count("appleave"); s("am task lock stop"); time.sleep(1); s("input keyevent HOME"); time.sleep(4)
            ck("leaving the exam is reported", open("stub.log").read().count("appleave") > n0); launch(); time.sleep(4); print("   back in app:", text()[:200]); g = accept(); time.sleep(3); ck("coming back shows the paper again", "EXAM PAPER" in wait("EXAM PAPER", 20)); ck("coming back pins again", pinned())
        tap("^HAND IN"); t = wait("RESULT PAGE", 30); ck(f"exam {turn}: hand in leads to the result", bool(t) and "ERR_" not in t, t[:200]); time.sleep(2); ck(f"exam {turn}: unpinned after hand in", not pinned()); ck(f"exam {turn}: status bar back after hand in", bars()); ck(f"exam {turn}: screenshots work again", not black(shot(f"lock-result{turn}") or Image.new("RGB", (400, 800))))
        tap("^BACK HOME"); ck(f"exam {turn}: home again", bool(wait("START EXAM", 30)))
        if turn == 1: ck("no leave reported in a clean exam", "appleave" not in open("stub.log").read())
    s("input keyevent BACK"); time.sleep(1); t = text(); ck("back after an exam shows no form error", "ERR_" not in t, t[:120]); print(open("stub.log").read()); done()

if sys.argv[1] == "back":  # leaving the app with Android's back button from the home page
    print(sh("install", "-g", "test.apk", t=300).decode()[-200:]); time.sleep(60); sh("logcat", "-b", "all", "-c")  # Google's own start-up work settles first
    for n in range(8):
        launch(); wait("START EXAM", 60); s("input keyevent BACK"); time.sleep(4); print("   round", n, "after back:", text()[:80], "| process", s(f"pidof {PKG}").strip() or "gone", flush=True)
    done()

if sys.argv[1] == "blind":  # does the page sometimes stop when the exam lock goes on or off, and what wakes it?
    starts = lambda: open("stub.log").read().count("POST /exam/start")
    homes = lambda: open("stub.log").read().count("STUB GET / ")
    print("   SYSTEM", s("getprop ro.build.version.release").strip(), s("dumpsys webviewupdate | grep -i 'current webview package'").strip())
    import os
    if os.environ.get("TURN", "").startswith("nofreeze"):
        s("settings put global cached_apps_freezer disabled; device_config put activity_manager_native_boot use_freezer false"); s("stop; start"); time.sleep(5); subprocess.run(["adb", "root"]); time.sleep(3); s("stop; start"); time.sleep(40)
        for _ in range(60):
            if s("getprop sys.boot_completed").strip() == "1" and "package:" in s("pm path android"): break
            time.sleep(2)
        time.sleep(15); s("input keyevent 82"); s("settings put global hide_error_dialogs 1")
    print("   FREEZER", s("dumpsys activity settings | grep -i -E 'use_freezer|freezer'").strip().replace("\n", " ; ")[:400])
    print(sh("install", "-g", "test.apk", t=300).decode()[-200:]); launch(); wait("START EXAM", 90); stuck = late = 0
    procs = lambda: s("ps -A -o PID,S,WCHAN:24,NAME | grep -E 'sandboxed|alphavito'").strip().replace("\n", " ; ")
    for n in range(12):
        k = starts(); h = homes(); sh("logcat", "-b", "all", "-c"); got = tap("^START EXAM")
        t = wait("emulator", 15); g2 = tap("(?i)^ok$"); w = wait("START EXAM", 12)
        if got and t and w: continue
        im = shot(f"stuck{n}a"); k = starts(); x, y = seen["^START EXAM"]; s(f"input tap {x} {y}"); time.sleep(4); alive = starts() > k
        print("   CASE round", n, "| home asked from server:", homes() > h, "| finger works:", alive, "| reader sees:", text()[:60], "|", procs(), flush=True); shot(f"stuck{n}b")
        for l in s("logcat -d -b all | grep -i -E 'freez|frozen|chromium|sandboxed|BLAST|SurfaceSync|alphavito' | grep -v -i 'nativeloader|Aconfig|BindAttrib|uiautomator' | tail -60").splitlines(): print("   LOGCAT", l[6:270])
        if alive:
            late += 1; tap("(?i)^ok$"); wait("START EXAM", 12); continue
        stuck += 1; s("input keyevent HOME"); time.sleep(2); launch(); time.sleep(4); k = starts(); s(f"input tap {x} {y}"); time.sleep(4); print("   after leaving and coming back, finger works:", starts() > k, "|", procs(), flush=True); shot(f"stuck{n}c")
        stop(); launch(); wait("START EXAM", 60); print("   after closing and opening again:", text()[:60])
        if stuck == 2: break
    ck("the page never stops", stuck == 0, f"stuck {stuck}, only the reader late {late}, rounds {n + 1}"); done()

if sys.argv[1] == "student":  # what a student does, judged by what reaches the academy, not by the screen reader
    import os
    log = lambda r: open("stub.log").read().count(r)
    settle = 150 if os.environ.get("TURN", "").startswith("calm") else 0
    print(sh("install", "-g", "test.apk", t=300).decode()[-200:]); s("settings put global av_test 1"); time.sleep(settle); fails = []; gone = 0
    def press(rx):  # by sight if the reader has it, otherwise where it was before
        for _ in range(8):
            if tap(rx): return "read"
            time.sleep(1)
        if rx not in seen: return "never seen"
        x, y = seen[rx]; s(f"input tap {x} {y}"); return "blind"
    def state(tag, n):
        pid = s(f"pidof {PKG}").strip(); print("   CASE", tag, "attempt", n, "| app running:", pid or "NO", "| reader:", text()[:60], "| top:", s("dumpsys window | grep -E 'mCurrentFocus'").strip()[:150], flush=True)
        print("   PROCS", s("for p in $(pgrep -f 'sandboxed|alphavito'); do echo $p $(cat /proc/$p/oom_score_adj) $(cat /sys/fs/cgroup/uid_*/pid_$p/cgroup.freeze 2>/dev/null) $(tr '\\0' ' ' < /proc/$p/cmdline | cut -c1-70); done").strip().replace("\n", " ; ")[:700])
        for l in s("logcat -d -b all | grep -i -E 'am_kill|am_proc_died|has died|frozen|unfroz|renderer|libc    :|F DEBUG|AndroidRuntime: (FATAL|Process)|alphavito' | grep -v -i 'nativeloader|BindAttrib|uiautomator' | tail -25").splitlines(): print("   LOGCAT", l[6:260])
        shot(f"{tag}{n}"); return pid
    N = 7
    for n in range(N):
        sh("logcat", "-b", "all", "-c"); stop(); launch(); wait("START EXAM", 90); a = log("POST /exam/start"); b = log("POST /exam/submit"); c = log("GET /result")
        how1 = press("^START EXAM"); time.sleep(3)
        if log("POST /exam/start") == a: fails.append("start"); state("start", n); continue
        time.sleep(3); g = accept(); time.sleep(3); how2 = press("^HAND IN"); time.sleep(4)
        if log("POST /exam/submit") == b:
            time.sleep(8); press("^HAND IN"); time.sleep(4)  # as a student would: press again
            second = log("POST /exam/submit") > b; pid = state("handin", n); print("   second press worked:", second)
            if not second: fails.append("hand in" if pid else "app closed by Android"); continue
        time.sleep(2); how3 = press("^BACK HOME"); time.sleep(4); p2 = pinned(); print("   attempt", n, "| start", how1, "| pin", g, "| hand in", how2, "| home", how3, "| result asked:", log("GET /result") > c, "| still pinned:", p2, flush=True)
        if log("GET /result") == c: fails.append("result"); state("result", n)
        if p2: fails.append("pinned")
    ck("a student can start, sit and hand in every time", not fails, f"{N - len(fails)} of {N} fine; " + ", ".join(fails)); done()

def cdp(js):  # asks the page itself, past the screen reader and the picture
    import json, urllib.request, websocket
    try:
        pid = s(f"pidof {PKG}").strip(); subprocess.run(["adb", "forward", "tcp:9222", f"localabstract:webview_devtools_remote_{pid}"], capture_output=True)
        pages = json.load(urllib.request.urlopen("http://127.0.0.1:9222/json", timeout=8)); w = websocket.create_connection(pages[0]["webSocketDebuggerUrl"], suppress_origin=True, timeout=8)
        w.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": js, "awaitPromise": True, "returnByValue": True}}))
        for _ in range(20):
            m = json.loads(w.recv())
            if m.get("id") == 1: w.close(); return f"{len(pages)} page(s) {[p['url'] for p in pages]} {json.dumps(m.get('result', {}).get('result', {}).get('value', m))[:600]}"
    except Exception as e: return f"no answer: {type(e).__name__} {e}"[:200]
WHAT = "(async()=>{const t=await Promise.race([new Promise(r=>requestAnimationFrame(()=>r('draws'))),new Promise(r=>setTimeout(()=>r('NOT drawing'),2500))]);return [location.href,document.readyState,document.visibilityState,document.hasFocus(),t,document.body.innerText.slice(0,60),innerWidth+'x'+innerHeight].join(' | ')})()"
if sys.argv[1] == "refuse":  # the app refuses the exam (as it does in any emulator) and sends the student home, over and over
    import os
    log = lambda r: open("stub.log").read().count(r)
    print(sh("install", "-g", "test.apk", t=300).decode()[-200:]); bad_n = total = 0; kinds = []
    for n in range(7):
        s(f"pm clear {PKG}"); launch()
        if not wait("START EXAM", 90): shot(f"nohome{n}"); print("   no home page", cdp(WHAT)); continue
        for m in range(4):
            total += 1; sh("logcat", "-b", "all", "-c"); k = log("POST /exam/start"); h = log("STUB GET / "); tap("^START EXAM")
            if "^START EXAM" in seen and log("POST /exam/start") == k: x, y = seen["^START EXAM"]; s(f"input tap {x} {y}"); time.sleep(2)
            t = wait("emulator", 15); tap("(?i)^ok$"); time.sleep(3)
            a = shot(f"r{n}_{m}"); k = log("POST /exam/start"); x, y = seen["^START EXAM"]; s(f"input tap {x} {y}"); time.sleep(3.5); alive = log("POST /exam/start") > k
            if alive: wait("emulator", 15); tap("(?i)^ok$"); time.sleep(2); continue
            bad_n += 1; pid = s(f"pidof {PKG}").strip(); print("   CASE launch", n, "round", m, "| refusal seen", bool(t), "| home asked", log("STUB GET / ") > h, "| app", pid or "NO", "| reader:", text()[:70], flush=True); kinds.append("frozen" if pid else "closed by Android")
            print("   PAGE", cdp(WHAT), flush=True); print("   FOCUS", s("dumpsys window | grep -E 'mCurrentFocus|mFocusedApp'").strip().replace("\n", " ; ")[:300])
            print("   VIEWS", s(f"dumpsys activity {PKG} | grep -E 'RustWebView|ViewRoot:|mAppVisible|mStopped|mResumed|DecorView|Looper|Message|Dialog' | head -25").replace("\n", " ; ")[:1500])
            for l in s("logcat -d -b all | grep -v -i -E 'nativeloader|BindAttrib|uiautomator|Aconfig|RustStdout'" + (f" | grep -E ' {pid} |am_|wm_|webview|chromium|sandbox|has died'" if pid else " | grep -E 'am_|has died|libc|DEBUG|lowmem'") + " | tail -70").splitlines(): print("   LOGCAT", l[6:250])
            s("input keyevent HOME"); time.sleep(2); launch(); time.sleep(4); print("   after leaving and coming back | reader:", text()[:60], "|", cdp(WHAT), flush=True); shot(f"back{n}_{m}"); stop(); break
    ck("after every refused exam the student is back on a working home page", bad_n == 0, f"{total - bad_n} of {total} fine {kinds}"); print("\n".join(x for x in open("stub.log").read().splitlines()[-40:])); done()

if sys.argv[1] == "rebuild":  # Android builds a new window for the app while it runs: does everything follow?
    log = lambda r: open("stub.log").read().count(r)
    made = lambda: len(re.findall(r"wm_relaunch\w*activity: \[[^\n]*alphavito", s("logcat -d -b events")))
    print(sh("install", "-g", "test.apk", t=300).decode()[-200:]); dens = int(re.findall(r"(\d+)", s("wm density"))[-1])
    CHANGES = [("display size", lambda on: s(f"wm density {dens - 40 if on else dens}")), ("font size", lambda on: s(f"settings put system font_scale {'1.15' if on else '1.0'}")),
        ("dark mode", lambda on: s(f"cmd uimode night {'yes' if on else 'no'}")), ("language", lambda on: s("am broadcast -a com.android.intent.action.SET_LOCALE --es com.android.intent.extra.LOCALE " + ("ar_EG" if on else "en_US") + " com.android.customlocale2 >/dev/null; " + f"cmd locale set-app-locales {PKG} --locales {'ar-EG' if on else 'en-US'}"))]
    def exam(tag):  # a whole exam, with every part of the lock checked
        k, b = log("POST /exam/start"), log("POST /exam/submit"); leaves = log("appleave"); g0 = tap("^START EXAM"); time.sleep(4); ck(f"{tag}: exam starts", log("POST /exam/start") > k, g0); g = accept(); time.sleep(2)
        ck(f"{tag}: pinned", pinned(), g); ck(f"{tag}: screenshot blocked", secure(shot(tag.replace(" ", "-")))); ck(f"{tag}: status bar hidden", not bars()); s("input keyevent BACK"); time.sleep(1.5); ck(f"{tag}: back button does nothing", "EXAM PAPER" in wait("EXAM PAPER", 10)); ck(f"{tag}: no leave reported", log("appleave") == leaves)
        tap("^HAND IN"); ck(f"{tag}: handed in", bool(wait("RESULT PAGE", 25)) and log("POST /exam/submit") > b); time.sleep(2); ck(f"{tag}: unlocked afterwards", not pinned() and bars() and not secure(shot(tag.replace(" ", "-") + "-after")))
        tap("^BACK HOME"); ck(f"{tag}: home", bool(wait("START EXAM", 25)))
    for name, change in CHANGES:
        s("settings put global av_test 0"); stop(); s("logcat -b events -c"); launch(); wait("START EXAM", 90); change(True); time.sleep(9); n = made(); t = wait("START EXAM", 60); print("   ", name, "changed: window rebuilt", n, "time(s)", flush=True); ck(f"{name}: app still works after the change", bool(t))
        h = log("STUB GET / "); tap("^START EXAM"); ck(f"{name}: refusal shows", bool(wait("emulator", 20))); tap("(?i)^ok$"); time.sleep(4); k = log("POST /exam/start"); a = tap("^START EXAM"); time.sleep(4); ck(f"{name}: after a refused exam the home page is there and works", bool(a) and log("POST /exam/start") > k and log("STUB GET / ") > h); wait("emulator", 15); tap("(?i)^ok$"); wait("START EXAM", 20)
        s("settings put global av_test 1"); exam(name); change(False); time.sleep(6)
    stop(); launch(); wait("START EXAM", 90); s("logcat -b events -c"); tap("^START EXAM"); time.sleep(4); accept(); time.sleep(2); s(f"wm density {dens - 40}"); time.sleep(3); shot("mid-exam-rebuild"); time.sleep(7); n = made(); t = wait("START EXAM", 60)
    print("    in the middle of an exam: window rebuilt", n, "time(s)"); ck("rebuilt in the middle of an exam: back on the home page", bool(t)); ck("rebuilt in the middle of an exam: unlocked there", not pinned() and bars() and not secure(shot("mid-exam-home"))); exam("the exam after that"); s("wm density reset"); done()
