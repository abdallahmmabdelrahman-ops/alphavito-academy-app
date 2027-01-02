package com.alphavito.academy

// The Android side of the Alphavito Academy app (called from src-tauri/src/android.rs):
// - deviceId: the Android ID, maker and model, which the app hashes into the identity it sends.
// - sign: signs the academy's challenge with this phone's key from Android's key store (made on first
//   use, in the security chip where the phone has one; it cannot be exported).
// - checkUpdate: downloads a newer APK named by android.json and opens Android's installer.
// - setExam: the exam lock. While an exam page is open the screen is hidden from screenshots, screen
//   recording and casting, other apps' floating windows are hidden, the app is pinned to the screen
//   (Android asks the person once), the clipboard is kept empty and the back button does nothing.
//   Leaving the app (home button, recent apps, a call, unpinning, split screen) is reported to the
//   academy. The exam does not start in an emulator or while an installed app has accessibility
//   access (such apps can read or control the screen).

import android.accessibilityservice.AccessibilityServiceInfo
import android.app.Activity
import android.app.ActivityManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import android.view.ViewGroup
import android.view.WindowManager
import android.view.accessibility.AccessibilityManager
import android.webkit.WebView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.math.BigInteger
import java.net.HttpURLConnection
import java.net.URL
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import org.json.JSONObject

@InvokeArg
class SignArgs {
  var message: String = ""
}

@InvokeArg
class UpdateArgs {
  var version: String = ""
  var json: String = ""
  var prefix: String = ""
}

@InvokeArg
class ExamArgs {
  var on: Boolean = false
  var leftJs: String = ""
  var captureJs: String = ""
  var home: String = ""
}

@TauriPlugin
class ExamLockPlugin(first: Activity) : Plugin(first) {
  // The window the student sees. Android can build a new one while the app runs (a new font size, display size,
  // language or wallpaper colours); attach() then moves the lock over to it.
  private var activity: Activity = first
  private val alias = "alphavito-exam-key"
  private var webView: WebView? = null

  // Exam state. Only touched on the main thread.
  private var inExam = false
  private var generation = 0
  private var leftJs = ""
  private var captureJs = ""
  private var home = ""
  private var reportedMultiWindow = false

  private val backBlock = object : OnBackPressedCallback(false) {
    override fun handleOnBackPressed() {
      Toast.makeText(activity, "Finish the exam first. / أنهِ الاختبار أولًا.", Toast.LENGTH_SHORT).show()
    }
  }

  private val clipboardWatch = ClipboardManager.OnPrimaryClipChangedListener {
    if (inExam) clearClipboard()
  }

  override fun load(webView: WebView) {
    this.webView = webView
    current = this
    // The window may have been rebuilt before the page was ready: use the one the page is in.
    (webView.context as? AppCompatActivity)?.let { activity = it }
    (activity as AppCompatActivity).let { it.onBackPressedDispatcher.addCallback(it, backBlock) }
  }

  /** Android rebuilt the window: everything from here on applies to the new window and its page, never to the old ones. */
  private fun attach(newActivity: AppCompatActivity, newWebView: WebView) {
    if (newActivity === activity && newWebView === webView) return
    val old = webView
    activity = newActivity
    webView = newWebView
    // Tauri's own back button handling stays on the first window, so the new one gets its own. backBlock comes last
    // and so wins during an exam.
    newActivity.onBackPressedDispatcher.addCallback(newActivity, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        if (newWebView.canGoBack()) {
          newWebView.goBack()
        } else {
          isEnabled = false
          newActivity.onBackPressedDispatcher.onBackPressed()
          isEnabled = true
        }
      }
    })
    newActivity.onBackPressedDispatcher.addCallback(newActivity, backBlock)
    // The new page starts at the opening screen, which ends the exam lock as any page outside the exam does.
    // Until then the new window is locked like the old one.
    if (inExam) lockWindow()
    if (old != null && old !== newWebView) {
      // Not at once: the old page may still be sending its "left the exam" report.
      Handler(Looper.getMainLooper()).postDelayed({
        try {
          old.stopLoading()
          (old.parent as? ViewGroup)?.removeView(old)
          old.destroy()
        } catch (e: Exception) {}
      }, 2000)
    }
  }

  // ---------- identity and key ----------

  @Command
  fun deviceId(invoke: Invoke) {
    val id = Settings.Secure.getString(activity.contentResolver, Settings.Secure.ANDROID_ID) ?: ""
    val r = JSObject()
    r.put("id", id)
    r.put("maker", Build.MANUFACTURER ?: "")
    r.put("model", Build.MODEL ?: "")
    invoke.resolve(r)
  }

  @Command
  fun sign(invoke: Invoke) {
    Thread {
      try {
        val args = invoke.parseArgs(SignArgs::class.java)
        val ks = KeyStore.getInstance("AndroidKeyStore")
        ks.load(null)
        if (ks.getEntry(alias, null) !is KeyStore.PrivateKeyEntry) createKey()
        val entry = ks.getEntry(alias, null) as KeyStore.PrivateKeyEntry
        val pub = entry.certificate.publicKey as ECPublicKey
        val raw = byteArrayOf(4) + fixed(pub.w.affineX) + fixed(pub.w.affineY)
        val s = Signature.getInstance("SHA256withECDSA")
        s.initSign(entry.privateKey)
        s.update(args.message.toByteArray(Charsets.UTF_8))
        val sig = derToRaw(s.sign())
        val r = JSObject()
        r.put("pub", hex(raw))
        r.put("sig", hex(sig))
        r.put("store", if (inHardware(entry.privateKey)) "tpm" else "file")
        invoke.resolve(r)
      } catch (e: Exception) {
        invoke.reject("This phone's security key could not be used: ${e.message}")
      }
    }.start()
  }

  private fun createKey() {
    fun spec(strongBox: Boolean): KeyGenParameterSpec {
      val b = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
        .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
        .setDigests(KeyProperties.DIGEST_SHA256)
      if (strongBox && Build.VERSION.SDK_INT >= 28) b.setIsStrongBoxBacked(true)
      return b.build()
    }
    val g = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore")
    try {
      g.initialize(spec(Build.VERSION.SDK_INT >= 28))
      g.generateKeyPair()
    } catch (e: Exception) {
      // No StrongBox chip on this phone: the trusted environment (or software on very old phones).
      g.initialize(spec(false))
      g.generateKeyPair()
    }
  }

  @Suppress("DEPRECATION")
  private fun inHardware(key: PrivateKey): Boolean {
    return try {
      val info = KeyFactory.getInstance(key.algorithm, "AndroidKeyStore").getKeySpec(key, KeyInfo::class.java)
      if (Build.VERSION.SDK_INT >= 31) {
        info.securityLevel == KeyProperties.SECURITY_LEVEL_TRUSTED_ENVIRONMENT ||
          info.securityLevel == KeyProperties.SECURITY_LEVEL_STRONGBOX
      } else {
        info.isInsideSecureHardware
      }
    } catch (e: Exception) {
      false
    }
  }

  private fun fixed(n: BigInteger): ByteArray {
    val b = n.toByteArray()
    return when {
      b.size == 32 -> b
      b.size > 32 -> b.copyOfRange(b.size - 32, b.size)
      else -> ByteArray(32 - b.size) + b
    }
  }

  // DER (SEQUENCE { INTEGER r, INTEGER s }) to the 64-byte r s form the academy checks.
  private fun derToRaw(der: ByteArray): ByteArray {
    var i = 0
    fun len(): Int {
      var l = der[i++].toInt() and 0xff
      if (l and 0x80 != 0) {
        val n = l and 0x7f
        l = 0
        repeat(n) { l = (l shl 8) or (der[i++].toInt() and 0xff) }
      }
      return l
    }
    fun int(): BigInteger {
      if (der[i++].toInt() != 2) throw IllegalArgumentException("bad signature")
      val l = len()
      val v = BigInteger(1, der.copyOfRange(i, i + l))
      i += l
      return v
    }
    if (der[i++].toInt() != 0x30) throw IllegalArgumentException("bad signature")
    len()
    val r = int()
    val s = int()
    return fixed(r) + fixed(s)
  }

  private fun hex(b: ByteArray): String = b.joinToString("") { "%02x".format(it) }

  // ---------- updates ----------

  @Command
  fun checkUpdate(invoke: Invoke) {
    Thread {
      try {
        val args = invoke.parseArgs(UpdateArgs::class.java)
        val c = URL(args.json).openConnection() as HttpURLConnection
        c.connectTimeout = 20000
        c.readTimeout = 20000
        c.useCaches = false
        val code = c.responseCode
        if (code == 404) {
          // No Android build has been published yet.
          invoke.resolve(JSObject().put("installing", false))
          return@Thread
        }
        if (code != 200) throw Exception("HTTP $code")
        val j = JSONObject(c.inputStream.bufferedReader().use { it.readText() })
        val latest = j.optString("version").removePrefix("v")
        val url = j.optString("url")
        val sha = j.optString("sha256").lowercase()
        if (!newer(latest, args.version)) {
          invoke.resolve(JSObject().put("installing", false))
          return@Thread
        }
        if (!url.startsWith(args.prefix) || !url.endsWith(".apk") || !Regex("^[a-f0-9]{64}$").matches(sha)) {
          throw Exception("bad update description")
        }
        val dir = File(activity.cacheDir, "updates")
        dir.deleteRecursively()
        dir.mkdirs()
        val file = File(dir, "alphavito-academy-$latest.apk")
        val d = URL(url).openConnection() as HttpURLConnection
        d.connectTimeout = 20000
        d.readTimeout = 60000
        if (d.responseCode != 200) throw Exception("HTTP ${d.responseCode}")
        val md = MessageDigest.getInstance("SHA-256")
        d.inputStream.use { input ->
          file.outputStream().use { out ->
            val buf = ByteArray(65536)
            while (true) {
              val n = input.read(buf)
              if (n < 0) break
              md.update(buf, 0, n)
              out.write(buf, 0, n)
            }
          }
        }
        if (hex(md.digest()) != sha) {
          file.delete()
          throw Exception("the downloaded update is damaged")
        }
        activity.runOnUiThread {
          if (Build.VERSION.SDK_INT >= 26 && !activity.packageManager.canRequestPackageInstalls()) {
            try {
              activity.startActivity(
                Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}"))
              )
            } catch (e: Exception) {}
            invoke.reject(
              "USER:Version $latest is ready. Android needs your permission: switch on \"Allow from this source\" for Alphavito Academy, come back and press Try again. / الإصدار $latest جاهز. فعّل \"السماح من هذا المصدر\" لتطبيق Alphavito Academy ثم ارجع واضغط Try again."
            )
            return@runOnUiThread
          }
          val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", file)
          val i = Intent(Intent.ACTION_VIEW)
          i.setDataAndType(uri, "application/vnd.android.package-archive")
          i.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
          activity.startActivity(i)
          invoke.reject(
            "USER:Version $latest must be installed before the academy opens. Press Update (or Install) in the window Android shows. If you closed it, press Try again. / يجب تثبيت الإصدار $latest قبل فتح الأكاديمية. اضغط تحديث (أو تثبيت) في النافذة التي يعرضها أندرويد، وإذا أغلقتها اضغط Try again."
          )
        }
      } catch (e: Exception) {
        invoke.reject("update check failed: ${e.message}")
      }
    }.start()
  }

  private fun newer(a: String, b: String): Boolean {
    val x = a.split(".").map { it.toIntOrNull() ?: 0 }
    val y = b.split(".").map { it.toIntOrNull() ?: 0 }
    for (k in 0 until maxOf(x.size, y.size)) {
      val p = x.getOrElse(k) { 0 }
      val q = y.getOrElse(k) { 0 }
      if (p != q) return p > q
    }
    return false
  }

  // ---------- exam lock ----------

  @Command
  fun setExam(invoke: Invoke) {
    val args = invoke.parseArgs(ExamArgs::class.java)
    activity.runOnUiThread {
      if (args.on) startExam(args) else endExam()
      invoke.resolve()
    }
  }

  private fun startExam(args: ExamArgs) {
    if (inExam) return
    inExam = true
    generation++
    leftJs = args.leftJs
    captureJs = args.captureJs
    home = args.home
    reportedMultiWindow = false
    lockWindow()
    backBlock.isEnabled = true
    clearClipboard()
    clipboard().addPrimaryClipChangedListener(clipboardWatch)

    val problem = startProblem()
    if (problem != null) {
      eval(captureJs)
      val b = AlertDialog.Builder(activity).setTitle("Alphavito Academy").setMessage(problem.first).setCancelable(false)
      if (problem.second != null) {
        b.setPositiveButton("Open settings / الإعدادات") { _, _ ->
          leave()
          try { activity.startActivity(problem.second) } catch (e: Exception) {}
        }
        b.setNegativeButton("Leave the exam / مغادرة") { _, _ -> leave() }
      } else {
        b.setPositiveButton("OK") { _, _ -> leave() }
      }
      b.show()
      return
    }
    pin()
  }

  /** No screenshots, no floating windows, full screen. */
  private fun lockWindow() {
    val w = activity.window
    w.addFlags(WindowManager.LayoutParams.FLAG_SECURE or WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    if (Build.VERSION.SDK_INT >= 31) w.setHideOverlayWindows(true)
    if (Build.VERSION.SDK_INT >= 33) activity.setRecentsScreenshotEnabled(false)
    val bars = WindowCompat.getInsetsController(w, w.decorView)
    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    bars.hide(WindowInsetsCompat.Type.systemBars())
  }

  private fun endExam() {
    if (!inExam) return
    inExam = false
    generation++
    val w = activity.window
    w.clearFlags(WindowManager.LayoutParams.FLAG_SECURE or WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    if (Build.VERSION.SDK_INT >= 31) w.setHideOverlayWindows(false)
    if (Build.VERSION.SDK_INT >= 33) activity.setRecentsScreenshotEnabled(true)
    WindowCompat.getInsetsController(w, w.decorView).show(WindowInsetsCompat.Type.systemBars())
    backBlock.isEnabled = false
    clipboard().removePrimaryClipChangedListener(clipboardWatch)
    // The pages behind the exam include ones that came from a form (start, hand in). Android's back button
    // would try to show those again and fail with net::ERR_CACHE_MISS, so the exam leaves no history behind.
    webView?.clearHistory()
    if (pinned()) {
      try { activity.stopLockTask() } catch (e: Exception) {}
    }
  }

  /** Why the exam cannot start here (message, and the settings page to open), or null. */
  private fun startProblem(): Pair<String, Intent?>? {
    emulator()?.let {
      return Pair(
        "The exam cannot be taken in an emulator ($it). Use your own phone.\n\nلا يمكن أداء الاختبار داخل محاكي. استخدم هاتفك الفعلي.",
        null
      )
    }
    val readers = screenReaders()
    if (readers.isNotEmpty()) {
      val list = readers.joinToString("\n") { "  • $it" }
      return Pair(
        "These apps have accessibility access, which lets them read or control the screen, and must be switched off for the exam:\n\n$list\n\n" +
          "Open settings → Accessibility (it may be under Installed apps or Downloaded apps), switch them off, then open the exam again.\n\n" +
          "هذه التطبيقات لديها صلاحية تسهيلات الاستخدام التي تتيح لها قراءة الشاشة أو التحكم فيها، ويجب إيقافها أثناء الاختبار. افتح الإعدادات ← تسهيلات الاستخدام وأوقفها، ثم افتح الاختبار مرة أخرى.",
        Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)
      )
    }
    if (activity.isInMultiWindowMode) {
      return Pair(
        "The exam must fill the whole screen. Close split screen or the pop-up window, then open the exam again.\n\nيجب أن يملأ الاختبار الشاشة بالكامل. أغلق تقسيم الشاشة أو النافذة المنبثقة ثم افتح الاختبار مرة أخرى.",
        null
      )
    }
    return null
  }

  private fun emulator(): String? {
    val f = (Build.FINGERPRINT ?: "").lowercase()
    val m = (Build.MODEL ?: "").lowercase()
    val h = (Build.HARDWARE ?: "").lowercase()
    val p = (Build.PRODUCT ?: "").lowercase()
    val b = (Build.BRAND ?: "").lowercase()
    val maker = (Build.MANUFACTURER ?: "").lowercase()
    val signs = f.startsWith("generic") || f.startsWith("unknown") || f.contains("emulator") || f.contains("vbox") ||
      f.contains("sdk_gphone") || m.contains("emulator") || m.contains("android sdk built for") ||
      h == "goldfish" || h == "ranchu" || h.contains("vbox") || h.contains("nox") || h.contains("ttvm") ||
      p.contains("sdk_gphone") || p == "sdk" || p == "google_sdk" || p.contains("emulator") || p.contains("simulator") ||
      p.contains("vbox") || p.contains("nox") || maker.contains("genymotion") || (b.startsWith("generic") && Build.DEVICE.startsWith("generic")) ||
      File("/system/bin/bstk").exists() || File("/dev/qemu_pipe").exists()
    return if (signs) "${Build.MANUFACTURER} ${Build.MODEL}".trim() else null
  }

  /** Accessibility services that are switched on and come from installed (not built-in) apps. */
  private fun screenReaders(): List<String> {
    val am = activity.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager
    val out = mutableListOf<String>()
    for (s in am.getEnabledAccessibilityServiceList(AccessibilityServiceInfo.FEEDBACK_ALL_MASK)) {
      val app = s.resolveInfo?.serviceInfo?.applicationInfo ?: continue
      val builtIn = (app.flags and (ApplicationInfo.FLAG_SYSTEM or ApplicationInfo.FLAG_UPDATED_SYSTEM_APP)) != 0
      if (builtIn || app.packageName == activity.packageName) continue
      val name = try { activity.packageManager.getApplicationLabel(app).toString() } catch (e: Exception) { app.packageName }
      if (!out.contains(name)) out.add(name)
    }
    return out
  }

  private fun pin() {
    if (pinned()) return
    // Android asks the person to pin the app; unpinning later counts as leaving the exam.
    try { activity.startLockTask() } catch (e: Exception) {}
  }

  private fun pinned(): Boolean {
    val am = activity.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
    return am.lockTaskModeState != ActivityManager.LOCK_TASK_MODE_NONE
  }

  private fun leave() {
    val wv = webView ?: return
    if (home.isNotEmpty()) wv.loadUrl(home)
  }

  private fun eval(js: String) {
    if (js.isNotEmpty()) webView?.evaluateJavascript(js, null)
  }

  private fun clipboard(): ClipboardManager =
    activity.applicationContext.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager

  private fun clearClipboard() {
    val c = clipboard()
    try {
      if (Build.VERSION.SDK_INT >= 28) c.clearPrimaryClip() else c.setPrimaryClip(ClipData.newPlainText("", ""))
    } catch (e: Exception) {}
  }

  // Leaving the app during an exam: home, recent apps, another app, a call, the screen turned off.
  override fun onPause(activity: AppCompatActivity) {
    if (inExam) eval(leftJs)
  }

  override fun onResume(activity: AppCompatActivity) {
    if (!inExam) return
    clearClipboard()
    val bars = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
    bars.hide(WindowInsetsCompat.Type.systemBars())
    // A rebuilt window whose page is not there yet: that page starts at the opening screen, outside the exam.
    if (activity !== this.activity) return
    // Accessibility apps switched on during the exam, or the app unpinned: leave the exam.
    val readers = screenReaders()
    if (readers.isNotEmpty()) {
      eval(captureJs)
      val g = generation
      AlertDialog.Builder(activity).setTitle("Alphavito Academy").setCancelable(false)
        .setMessage("${readers.joinToString(", ")} can read or control the screen, so the exam has been closed. Switch its accessibility access off, then open the exam again.\n\nتم إغلاق الاختبار لأن تطبيقًا لديه صلاحية تسهيلات الاستخدام. أوقفها ثم افتح الاختبار مرة أخرى.")
        .setPositiveButton("OK") { _, _ -> if (g == generation) leave() }
        .show()
      return
    }
    pin()
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    // The web view reads the phone's font size only when it is made.
    webView?.settings?.textZoom = (newConfig.fontScale * 100).toInt()
    if (inExam && activity.isInMultiWindowMode && !reportedMultiWindow) {
      reportedMultiWindow = true
      eval(leftJs)
    }
  }

  companion object {
    private var current: ExamLockPlugin? = null

    /** Called by MainActivity for every page view it gets, on the main thread. The first one comes before load(). */
    fun onPageView(activity: AppCompatActivity, webView: WebView) {
      current?.attach(activity, webView)
    }
  }
}
