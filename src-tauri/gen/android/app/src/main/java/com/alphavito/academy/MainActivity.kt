package com.alphavito.academy

import android.graphics.Color
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // White clock and battery icons: the strips behind Android's own bars show the window's black background
    // (see themes.xml), the same black as the top of every academy page, in light and dark mode.
    enableEdgeToEdge(SystemBarStyle.dark(Color.TRANSPARENT), SystemBarStyle.dark(Color.TRANSPARENT))
    super.onCreate(savedInstanceState)
    // Keep the academy clear of the status bar, the navigation bar, the camera cut-out and the
    // keyboard (Android draws apps under them). During an exam the bars are hidden, so it fills the screen.
    val root = findViewById<View>(android.R.id.content)
    ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
      val b = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      )
      v.setPadding(b.left, b.top, b.right, b.bottom)
      insets
    }
  }

  // Android can rebuild this window while the app runs; the exam lock must follow to the new one.
  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    ExamLockPlugin.onPageView(this, webView)
  }
}
