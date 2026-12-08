// Alphavito Academy desktop app.
//
// 1. On start it checks GitHub for a newer, signed release and installs it (the updater refuses any
//    file that is not signed with the Alphavito update key).
// 2. It reads the BIOS serial, the motherboard serial and the Windows machine ID, and hashes them
//    together. Only the hash leaves the computer.
// 3. The start-up page sends the hash to the academy (/app/hello), gets a one-time link back and opens
//    the academy in the window. The academy binds the person's "exam computer" to that hash.
// 4. While an exam page is open the window is full screen, kept on top, hidden from screenshots,
//    screen recording and screen sharing, and copy / paste / print are blocked. Leaving the window is
//    reported to the academy.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_updater::UpdaterExt;

const SITE_HOST: &str = "academy.alphavito.com";
const VERSION: &str = env!("CARGO_PKG_VERSION");

// Sign-in providers the academy may send people to. Everything else is blocked inside the app.
const ALLOWED_HOSTS: &[&str] = &[
    SITE_HOST,
    "accounts.google.com",
    "accounts.youtube.com",
    "login.microsoftonline.com",
    "login.live.com",
    "login.microsoft.com",
];

static IN_EXAM: AtomicBool = AtomicBool::new(false);

fn user_agent() -> String {
    format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0 AlphavitoAcademy/{VERSION}"
    )
}

// ---------- hardware identity ----------

fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

#[cfg(windows)]
fn wmi_value(con: &wmi::WMIConnection, query: &str, field: &str) -> String {
    use std::collections::HashMap;
    let rows: Vec<HashMap<String, wmi::Variant>> = match con.raw_query(query) {
        Ok(r) => r,
        Err(_) => return String::new(),
    };
    rows.into_iter()
        .filter_map(|mut r| match r.remove(field) {
            Some(wmi::Variant::String(s)) => Some(s.trim().to_string()),
            _ => None,
        })
        .find(|s| !s.is_empty())
        .unwrap_or_default()
}

#[cfg(windows)]
fn machine_guid() -> String {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags("SOFTWARE\\Microsoft\\Cryptography", KEY_READ | KEY_WOW64_64KEY)
        .and_then(|k| k.get_value::<String, _>("MachineGuid"))
        .unwrap_or_default()
        .trim()
        .to_lowercase()
}

/// BIOS serial + motherboard serial + Windows machine ID, hashed. Runs on its own thread so the
/// COM set-up for WMI cannot clash with the window's own COM apartment.
#[cfg(windows)]
fn hardware_hash() -> Result<String, String> {
    let (bios, board) = match wmi::WMIConnection::new() {
        Ok(con) => (
            wmi_value(&con, "SELECT SerialNumber FROM Win32_BIOS", "SerialNumber"),
            wmi_value(&con, "SELECT SerialNumber FROM Win32_BaseBoard", "SerialNumber"),
        ),
        Err(_) => (String::new(), String::new()),
    };
    let guid = machine_guid();
    if bios.is_empty() && board.is_empty() && guid.is_empty() {
        return Err("This computer's hardware identity could not be read.".into());
    }
    Ok(sha256_hex(&format!(
        "alphavito-academy|{}|{}|{}",
        bios.to_uppercase(),
        board.to_uppercase(),
        guid
    )))
}

#[cfg(not(windows))]
fn hardware_hash() -> Result<String, String> {
    // Development builds on other systems only.
    Ok(sha256_hex("alphavito-academy|development"))
}

// ---------- updates ----------

/// Returns true when an update was installed (the app then restarts into the new version).
async fn install_update(app: &AppHandle) -> Result<bool, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    match updater.check().await {
        Ok(Some(update)) => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.eval(&format!(
                    "window.setStatus && setStatus('Installing update {}…')",
                    update.version.replace('\'', "")
                ));
            }
            update
                .download_and_install(|_, _| {}, || {})
                .await
                .map_err(|e| e.to_string())?;
            app.restart();
        }
        Ok(None) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

// ---------- commands for the local start-up page ----------
// The start-up page (and only it: the academy website gets no access to these) checks for updates,
// asks for the hardware hash and then calls the academy's /app/hello itself.

/// Installs a newer signed release if there is one; the app then restarts into it.
#[tauri::command]
async fn check_updates(app: AppHandle) -> Result<bool, String> {
    install_update(&app).await
}

/// The hashed hardware identity of this computer, and the app version.
#[tauri::command]
async fn hardware() -> Result<serde_json::Value, String> {
    let hw = tauri::async_runtime::spawn_blocking(hardware_hash)
        .await
        .map_err(|e| e.to_string())??;
    Ok(serde_json::json!({ "hw": hw, "ver": VERSION }))
}

// ---------- exam lockdown ----------

/// Hide the window from screenshots, screen recording and screen sharing (shows as black).
#[cfg(windows)]
fn set_capture_block(w: &WebviewWindow, on: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};
    if let Ok(h) = w.hwnd() {
        unsafe {
            SetWindowDisplayAffinity(h.0 as _, if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
        }
    }
}

#[cfg(not(windows))]
fn set_capture_block(_w: &WebviewWindow, _on: bool) {}

fn set_exam_mode(w: &WebviewWindow, on: bool) {
    if IN_EXAM.swap(on, Ordering::SeqCst) == on {
        return;
    }
    set_capture_block(w, on);
    let _ = w.set_always_on_top(on);
    let _ = w.set_fullscreen(on);
    if !on {
        let _ = w.maximize();
    }
}

fn is_exam_url(u: &url::Url) -> bool {
    u.host_str() == Some(SITE_HOST) && (u.path() == "/exam" || u.path().starts_with("/exam/"))
}

/// Runs in every page. On exam pages it blocks copy, cut, paste, select-all, save, print and the
/// context menu, and hides the page when printing.
const LOCKDOWN_JS: &str = r#"
(function () {
  if (location.hostname !== "academy.alphavito.com") return;
  function inExam() { return location.pathname === "/exam" || location.pathname.indexOf("/exam/") === 0; }
  function stop(e) { if (inExam()) { e.preventDefault(); e.stopPropagation(); return false; } }
  ["copy", "cut", "paste", "contextmenu", "dragstart", "selectstart"].forEach(function (t) {
    document.addEventListener(t, function (e) {
      var tag = (e.target && e.target.tagName) || "";
      if (t === "selectstart" && (tag === "INPUT" || tag === "TEXTAREA")) return;
      stop(e);
    }, true);
  });
  document.addEventListener("keydown", function (e) {
    if (!inExam()) return;
    var k = String(e.key || "").toLowerCase();
    if ((e.ctrlKey || e.metaKey) && ["c", "x", "v", "a", "p", "s", "u"].indexOf(k) >= 0) stop(e);
    if (k === "f12" || k === "printscreen") stop(e);
  }, true);
  window.addEventListener("beforeprint", function () { if (inExam()) document.documentElement.style.visibility = "hidden"; });
  window.addEventListener("afterprint", function () { document.documentElement.style.visibility = ""; });
  var st = document.createElement("style");
  st.textContent = "@media print { html { display: none !important; } }";
  (document.head || document.documentElement).appendChild(st);
  var realPrint = window.print;
  window.print = function () { if (!inExam()) return realPrint.apply(window, arguments); };
})();
"#;

/// Reports leaving the exam window and shows a warning on the page.
const LEFT_EXAM_JS: &str = r#"
(function () {
  try {
    fetch("/security/event", { method: "POST", credentials: "same-origin", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ kind: "appleave", page: "exam", tz: Intl.DateTimeFormat().resolvedOptions().timeZone || "" }) });
  } catch (e) {}
  var id = "av-leave-warning";
  if (document.getElementById(id)) return;
  var d = document.createElement("div");
  d.id = id;
  d.style.cssText = "position:fixed;left:50%;top:16px;transform:translateX(-50%);z-index:2147483647;background:#a62626;color:#fff;padding:12px 18px;border-radius:10px;font:600 15px system-ui,sans-serif;box-shadow:0 8px 24px rgba(0,0,0,.3)";
  d.textContent = "You left the exam window. This has been recorded. / غادرت نافذة الاختبار وتم تسجيل ذلك.";
  document.body && document.body.appendChild(d);
  setTimeout(function () { d.remove(); }, 6000);
})();
"#;

fn build_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let handle = app.clone();
    let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Alphavito Academy")
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 600.0)
        .maximized(true)
        .user_agent(&user_agent())
        .initialization_script(LOCKDOWN_JS)
        .on_navigation(|u| {
            // The local start-up page, the academy and its sign-in providers only.
            match u.scheme() {
                "tauri" | "http" if u.host_str() == Some("tauri.localhost") || u.host_str() == Some("localhost") => true,
                "https" => u.host_str().map(|h| ALLOWED_HOSTS.contains(&h)).unwrap_or(false),
                _ => false,
            }
        })
        .on_page_load(move |w, payload| {
            if payload.event() == PageLoadEvent::Finished {
                if let Some(main) = handle.get_webview_window(w.label()) {
                    set_exam_mode(&main, is_exam_url(payload.url()));
                }
            }
        })
        .build()?;

    let w2 = w.clone();
    w.on_window_event(move |e| match e {
        WindowEvent::CloseRequested { api, .. } if IN_EXAM.load(Ordering::SeqCst) => {
            api.prevent_close();
            let _ = w2.eval("alert('Submit or finish the exam before closing the app.\\nأنهِ الاختبار قبل إغلاق التطبيق.')");
        }
        WindowEvent::Focused(false) if IN_EXAM.load(Ordering::SeqCst) => {
            let _ = w2.eval(LEFT_EXAM_JS);
            let _ = w2.set_focus();
        }
        _ => {}
    });
    Ok(w)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![check_updates, hardware])
        .setup(|app| {
            build_main_window(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Alphavito Academy");
}
