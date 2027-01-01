"""TEST BRANCH ONLY. Points a throwaway build at the stand-in academy in stub.py and lets it run in an emulator."""
import sys
HOST = sys.argv[1] if len(sys.argv) > 1 else "10.0.2.2"  # 127.0.0.1 on Windows
def sub(p, pairs):
    s = open(p, encoding="utf-8").read()
    for a, b in pairs:
        assert a in s, (p, a)
        s = s.replace(a, b)
    open(p, "w", encoding="utf-8").write(s)
sub("dist/index.html", [("https://academy.alphavito.com", f"http://{HOST}:8787")])
sub("src-tauri/tauri.conf.json", [("https://academy.alphavito.com", f"http://{HOST}:8787"), ("com.alphavito.academy", "com.alphavito.academy")])
sub("src-tauri/src/lib.rs", [('const SITE_HOST: &str = "academy.alphavito.com"', f'const SITE_HOST: &str = "{HOST}"'),
    ('location.hostname !== "academy.alphavito.com"', f'location.hostname !== "{HOST}"'), ('"https" => u.host_str()', '"https" | "http" => u.host_str()')])
sub("src-tauri/src/android.rs", [('"https://{}/"', '"http://{}:8787/"')])
sub("src-tauri/gen/android/app/build.gradle.kts", [('manifestPlaceholders["usesCleartextTraffic"] = "false"', 'manifestPlaceholders["usesCleartextTraffic"] = "true"')])
sub("src-tauri/gen/android/app/src/main/java/com/alphavito/academy/ExamLockPlugin.kt", [("private fun emulator(): String? {", "private fun emulator(): String? {\n    if (Settings.Global.getString(activity.contentResolver, \"av_test\") == \"1\") return null")])
sub("src-tauri/src/lib.rs", [("fn virtual_machine() -> Option<String> {\n    let con", "fn virtual_machine() -> Option<String> {\n    if VERSION == \"9.9.9\" { return None; }\n    let con"), ('"https://{SITE_HOST}/"', '"http://{SITE_HOST}:8787/"')])
