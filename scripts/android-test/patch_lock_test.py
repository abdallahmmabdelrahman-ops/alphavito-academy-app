"""TEST BRANCH ONLY. Points a throwaway build at the stand-in academy in stub.py and lets it run in an emulator."""
import re
def sub(p, pairs):
    s = open(p, encoding="utf-8").read()
    for a, b in pairs:
        assert a in s, (p, a)
        s = s.replace(a, b)
    open(p, "w", encoding="utf-8").write(s)
sub("dist/index.html", [("https://academy.alphavito.com", "http://10.0.2.2:8787")])
sub("src-tauri/tauri.conf.json", [("https://academy.alphavito.com", "http://10.0.2.2:8787"), ("com.alphavito.academy", "com.alphavito.academy")])
sub("src-tauri/src/lib.rs", [('const SITE_HOST: &str = "academy.alphavito.com"', 'const SITE_HOST: &str = "10.0.2.2"'),
    ('location.hostname !== "academy.alphavito.com"', 'location.hostname !== "10.0.2.2"'), ('"https" => u.host_str()', '"https" | "http" => u.host_str()')])
sub("src-tauri/src/android.rs", [('"https://{}/"', '"http://{}:8787/"')])
sub("src-tauri/gen/android/app/build.gradle.kts", [('manifestPlaceholders["usesCleartextTraffic"] = "false"', 'manifestPlaceholders["usesCleartextTraffic"] = "true"')])
sub("src-tauri/gen/android/app/src/main/java/com/alphavito/academy/ExamLockPlugin.kt", [("private fun emulator(): String? {", "private fun emulator(): String? {\n    if (Build.VERSION.SDK_INT > 0) return null")])
