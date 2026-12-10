// Alphavito Academy desktop app.
//
// 1. On start it checks GitHub for a newer, signed release and installs it (the updater refuses any
//    file that is not signed with the Alphavito update key).
// 2. It reads the BIOS serial, the motherboard serial and the Windows machine ID, and hashes them
//    together. Only the hash leaves the computer.
// 3. On first start it creates this computer's security key (ECDSA P-256) in the TPM security chip, or,
//    on a computer without one, in Windows' protected key store. The private half can never be
//    exported. Only the public half (the app's certificate) is sent to the academy.
// 4. The start-up page asks the academy for a one-time challenge, signs it with the key and sends the
//    signature, the public key and the hardware hash to /app/hello. The academy checks the signature,
//    gets a one-time link back and opens the academy in the window. The academy binds the person's
//    "exam computer" to the key and the hash together: a different key or computer is refused until
//    an administrator resets it.
// 5. While an exam page is open the window is full screen, kept on top, hidden from screenshots,
//    screen recording and screen sharing, and copy / paste / print are blocked. Leaving the window is
//    reported to the academy.
// 6. When an exam starts the app also (see lockdown.rs): closes the screen-capture, meeting and
//    remote-control programs from the academy's Safe Exam Browser block-list (after the person agrees),
//    closes them again if they are started during the exam, lets only the arrow keys and the mouse
//    work, keeps the clipboard empty, and refuses to run the exam in a virtual machine or over remote
//    desktop. Blocked attempts are reported to the academy.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

mod lockdown;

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
/// True while the app's own exam-start message is on screen (it takes focus from the exam window).
static DIALOG: AtomicBool = AtomicBool::new(false);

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

// ---------- security key (the app's certificate) ----------

#[cfg(windows)]
mod devkey {
    use sha2::{Digest, Sha256};
    use windows_sys::core::{HRESULT, PCWSTR};
    use windows_sys::Win32::Foundation::{NTE_BAD_KEYSET, NTE_EXISTS, NTE_NOT_FOUND};
    use windows_sys::Win32::Security::Cryptography::{
        NCryptCreatePersistedKey, NCryptExportKey, NCryptFinalizeKey, NCryptFreeObject, NCryptOpenKey,
        NCryptOpenStorageProvider, NCryptSignHash, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_P256_ALGORITHM,
        MS_KEY_STORAGE_PROVIDER, MS_PLATFORM_CRYPTO_PROVIDER, NCRYPT_KEY_HANDLE, NCRYPT_PROV_HANDLE,
        NCRYPT_SILENT_FLAG,
    };

    const KEY_NAME: &str = "Alphavito Academy device key v1";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn missing(code: HRESULT) -> bool {
        code == NTE_BAD_KEYSET || code == NTE_NOT_FOUND
    }

    struct Prov(NCRYPT_PROV_HANDLE);
    impl Drop for Prov {
        fn drop(&mut self) {
            unsafe { NCryptFreeObject(self.0) };
        }
    }
    pub struct Key(NCRYPT_KEY_HANDLE, &'static str);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe { NCryptFreeObject(self.0) };
        }
    }

    fn provider(name: PCWSTR) -> Result<Prov, HRESULT> {
        let mut h: NCRYPT_PROV_HANDLE = 0;
        let r = unsafe { NCryptOpenStorageProvider(&mut h, name, 0) };
        if r == 0 { Ok(Prov(h)) } else { Err(r) }
    }

    fn open(p: &Prov) -> Result<Option<NCRYPT_KEY_HANDLE>, HRESULT> {
        let name = wide(KEY_NAME);
        let mut k: NCRYPT_KEY_HANDLE = 0;
        let r = unsafe { NCryptOpenKey(p.0, &mut k, name.as_ptr(), 0, NCRYPT_SILENT_FLAG) };
        if r == 0 { Ok(Some(k)) } else if missing(r) { Ok(None) } else { Err(r) }
    }

    fn create(p: &Prov) -> Result<NCRYPT_KEY_HANDLE, HRESULT> {
        let name = wide(KEY_NAME);
        let mut k: NCRYPT_KEY_HANDLE = 0;
        // Not exportable (the default for a persisted key): the private half never leaves the store.
        let r = unsafe { NCryptCreatePersistedKey(p.0, &mut k, BCRYPT_ECDSA_P256_ALGORITHM, name.as_ptr(), 0, 0) };
        if r != 0 {
            return Err(r);
        }
        let r = unsafe { NCryptFinalizeKey(k, NCRYPT_SILENT_FLAG) };
        if r != 0 {
            unsafe { NCryptFreeObject(k) };
            return Err(r);
        }
        Ok(k)
    }

    /// Opens this computer's key, creating it on first use: in the TPM chip when there is one,
    /// otherwise in Windows' software key store (protected by Windows for this user).
    pub fn load() -> Result<Key, String> {
        let tpm = provider(MS_PLATFORM_CRYPTO_PROVIDER).ok();
        let soft = provider(MS_KEY_STORAGE_PROVIDER).map_err(|e| format!("Windows key store unavailable (0x{:08X}).", e as u32))?;
        if let Some(p) = &tpm {
            // A TPM that exists but does not answer must not lead to a new key (that would lock the person out).
            match open(p) {
                Ok(Some(k)) => return Ok(Key(k, "tpm")),
                Ok(None) => {}
                Err(e) => return Err(format!("The security chip (TPM) did not answer (0x{:08X}). Restart the computer and try again.", e as u32)),
            }
        }
        match open(&soft) {
            Ok(Some(k)) => return Ok(Key(k, "file")),
            Ok(None) => {}
            Err(e) => return Err(format!("The Windows key store did not answer (0x{:08X}).", e as u32)),
        }
        if let Some(p) = &tpm {
            match create(p) {
                Ok(k) => return Ok(Key(k, "tpm")),
                Err(e) if e == NTE_EXISTS => {
                    if let Ok(Some(k)) = open(p) { return Ok(Key(k, "tpm")); }
                }
                Err(_) => {} // TPM 1.2 or no ECC support: use the software store.
            }
        }
        match create(&soft) {
            Ok(k) => Ok(Key(k, "file")),
            Err(e) if e == NTE_EXISTS => open(&soft).ok().flatten().map(|k| Key(k, "file")).ok_or_else(|| "The Windows key store did not answer.".into()),
            Err(e) => Err(format!("Could not create this computer's security key (0x{:08X}).", e as u32)),
        }
    }

    impl Key {
        pub fn store(&self) -> &'static str {
            self.1
        }

        /// The public key as an uncompressed P-256 point: 04 || X || Y (65 bytes).
        pub fn public(&self) -> Result<Vec<u8>, String> {
            let mut buf = [0u8; 128];
            let mut n: u32 = 0;
            let r = unsafe { NCryptExportKey(self.0, 0, BCRYPT_ECCPUBLIC_BLOB, std::ptr::null(), buf.as_mut_ptr(), buf.len() as u32, &mut n, 0) };
            if r != 0 || n != 72 {
                return Err(format!("Could not read the public key (0x{:08X}).", r as u32));
            }
            // BCRYPT_ECCKEY_BLOB: magic (4) + key size (4) + X (32) + Y (32).
            let mut out = vec![4u8];
            out.extend_from_slice(&buf[8..72]);
            Ok(out)
        }

        /// ECDSA P-256 / SHA-256 signature, r || s (64 bytes).
        pub fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, String> {
            let hash = Sha256::digest(msg);
            let mut sig = [0u8; 64];
            let mut n: u32 = 0;
            let r = unsafe { NCryptSignHash(self.0, std::ptr::null(), hash.as_ptr(), hash.len() as u32, sig.as_mut_ptr(), 64, &mut n, NCRYPT_SILENT_FLAG) };
            if r != 0 || n != 64 {
                return Err(format!("Could not sign with the security key (0x{:08X}).", r as u32));
            }
            Ok(sig.to_vec())
        }
    }
}

/// Signs the academy's one-time challenge with this computer's key.
#[cfg(windows)]
fn device_proof_blocking(chal: String, hw: String) -> Result<serde_json::Value, String> {
    let key = devkey::load()?;
    let public = key.public()?;
    let sig = key.sign(format!("alphavito-app-v1|{chal}|{hw}").as_bytes())?;
    Ok(serde_json::json!({ "pub": hex::encode(public), "sig": hex::encode(sig), "store": key.store() }))
}

#[cfg(not(windows))]
fn device_proof_blocking(_chal: String, _hw: String) -> Result<serde_json::Value, String> {
    Err("The security key is only available on Windows.".into())
}

// ---------- updates ----------

/// Returns true when an update was installed (the app then restarts into the new version).
async fn install_update(app: &AppHandle) -> Result<bool, String> {
    // HTTPS only, signature checked against the Alphavito update key, newer versions only.
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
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

/// Signs the academy's one-time challenge with this computer's security key (created on first use).
#[tauri::command]
async fn device_proof(chal: String, hw: String) -> Result<serde_json::Value, String> {
    if chal.len() > 200 || !chal.chars().all(|c| c.is_ascii_hexdigit() || c == '~') || hw.len() != 64 || !hw.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Bad challenge from the academy.".into());
    }
    tauri::async_runtime::spawn_blocking(move || device_proof_blocking(chal, hw))
        .await
        .map_err(|e| e.to_string())?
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
    lockdown::set_active(on);
    #[cfg(windows)]
    {
        if on {
            lockdown::begin();
            let app = w.app_handle().clone();
            std::thread::spawn(move || exam_start_checks(app, lockdown::generation()));
        } else {
            lockdown::end();
        }
    }
    if !on {
        let _ = w.maximize();
    }
}

// ---------- exam start checks (Windows) ----------

const TITLE: &str = "Alphavito Academy";

#[cfg(windows)]
fn hwnd_of(app: &AppHandle) -> isize {
    app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0)
}

/// Takes the person out of the exam page (the academy keeps their saved answers).
fn leave_exam(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        if let Ok(u) = url::Url::parse(&format!("https://{SITE_HOST}/")) {
            let _ = w.navigate(u);
        }
    }
}

/// Shows an app message without it counting as leaving the exam window.
#[cfg(windows)]
fn dialog<T>(f: impl FnOnce() -> T) -> T {
    DIALOG.store(true, Ordering::SeqCst);
    let r = f();
    DIALOG.store(false, Ordering::SeqCst);
    if let Some(w) = APP.get().and_then(|a| a.get_webview_window("main")) {
        let _ = w.set_focus();
    }
    r
}

static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// Virtual machine maker or model, if this Windows runs in one.
#[cfg(windows)]
fn virtual_machine() -> Option<String> {
    let con = wmi::WMIConnection::new().ok()?;
    let maker = wmi_value(&con, "SELECT Manufacturer FROM Win32_ComputerSystem", "Manufacturer");
    let model = wmi_value(&con, "SELECT Model FROM Win32_ComputerSystem", "Model");
    let both = format!("{maker} {model}").to_lowercase();
    const SIGNS: &[&str] = &[
        "virtual machine", "vmware", "virtualbox", "innotek", "qemu", "kvm", "bochs", "parallels", "xen", "hvm domu",
    ];
    if SIGNS.iter().any(|s| both.contains(s)) { Some(format!("{maker} {model}").trim().to_string()) } else { None }
}

#[cfg(windows)]
fn exam_start_checks(app: AppHandle, gen: u64) {
    let same = || lockdown::active() && lockdown::generation() == gen;
    let hwnd = hwnd_of(&app);

    if lockdown::remote_session() {
        report(&app, "capture");
        dialog(|| lockdown::tell(hwnd, TITLE, "The exam cannot be taken over Remote Desktop. Sit the exam at the computer itself.\n\nلا يمكن أداء الاختبار عبر سطح المكتب البعيد. أدِّ الاختبار على الجهاز نفسه."));
        if same() {
            leave_exam(&app);
        }
        return;
    }
    if let Some(vm) = virtual_machine() {
        report(&app, "capture");
        let msg = format!("The exam cannot be taken in a virtual machine ({vm}). Use your own computer.\n\nلا يمكن أداء الاختبار داخل جهاز افتراضي. استخدم جهازك الفعلي.");
        dialog(|| lockdown::tell(hwnd, TITLE, &msg));
        if same() {
            leave_exam(&app);
        }
        return;
    }
    if !same() {
        return;
    }

    let found = lockdown::running_programs();
    let helpers: Vec<_> = found.iter().filter(|f| f.tier == lockdown::Tier::Helper).cloned().collect();
    let _ = lockdown::close(&helpers);
    let must: Vec<_> = found.into_iter().filter(|f| f.tier == lockdown::Tier::Program).collect();
    if !must.is_empty() {
        let mut names: Vec<String> = must.iter().map(|f| f.name.clone()).collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        let list = names.iter().map(|n| format!("  • {n}")).collect::<Vec<_>>().join("\n");
        let msg = format!(
            "These programs can record or share the screen and must be closed for the exam:\n\n{list}\n\n\
             OK closes them now (save your work in them first). Cancel leaves the exam.\n\n\
             هذه البرامج يمكنها تسجيل الشاشة أو مشاركتها ويجب إغلاقها أثناء الاختبار. اضغط OK لإغلاقها الآن، أو Cancel لمغادرة الاختبار."
        );
        let ok = dialog(|| lockdown::ask(hwnd, TITLE, &msg));
        if !same() {
            return;
        }
        if !ok {
            return leave_exam(&app);
        }
        let stuck = lockdown::close(&must);
        if !stuck.is_empty() {
            let msg = format!(
                "Windows did not let the app close: {}. Close it yourself (or restart the computer), then open the exam again.\n\n\
                 لم يسمح ويندوز للتطبيق بإغلاق البرنامج. أغلقه بنفسك أو أعد تشغيل الجهاز، ثم افتح الاختبار مرة أخرى.",
                stuck.join(", ")
            );
            dialog(|| lockdown::tell(hwnd, TITLE, &msg));
            if same() {
                leave_exam(&app);
            }
            return;
        }
    }
    if same() {
        lockdown::clear_clipboard();
        lockdown::watch();
    }
}

/// Sends a security event to the academy from the exam page (the academy e-mails the administrators).
fn report(app: &AppHandle, kind: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let js = format!(
            "(function(){{try{{if(location.hostname!=='{SITE_HOST}')return;fetch('/security/event',{{method:'POST',credentials:'same-origin',headers:{{'Content-Type':'application/json'}},body:JSON.stringify({{kind:'{kind}',page:'exam',tz:Intl.DateTimeFormat().resolvedOptions().timeZone||''}})}});}}catch(e){{}}}})();"
        );
        let _ = w.eval(&js);
    }
}

/// A short warning at the top of the exam page.
fn banner(app: &AppHandle, text: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let t = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
        let js = format!(
            "(function(){{var d=document.createElement('div');d.style.cssText='position:fixed;left:50%;top:16px;transform:translateX(-50%);z-index:2147483647;background:#a62626;color:#fff;padding:12px 18px;border-radius:10px;font:600 15px system-ui,sans-serif;box-shadow:0 8px 24px rgba(0,0,0,.3);max-width:80vw';d.textContent={t};document.body&&document.body.appendChild(d);setTimeout(function(){{d.remove();}},7000);}})();"
        );
        let _ = w.eval(&js);
    }
}

/// Turns lockdown events into reports to the academy, at most one of each kind every 20 seconds.
fn report_events(app: AppHandle, rx: std::sync::mpsc::Receiver<lockdown::Event>) {
    use lockdown::Event;
    let mut last: std::collections::HashMap<&'static str, Instant> = std::collections::HashMap::new();
    for e in rx {
        if !IN_EXAM.load(Ordering::SeqCst) {
            continue;
        }
        let kind: &'static str = match &e {
            Event::PrintScreen => "printscreen",
            Event::Snip => "snip",
            Event::Copy => "copy",
            Event::Closed(_) | Event::CannotClose(_) | Event::Remote => "capture",
        };
        match &e {
            Event::Closed(n) => banner(&app, &format!("{n} was closed: screen capture is not allowed during the exam. This has been recorded. / تم إغلاق {n}: تصوير الشاشة غير مسموح أثناء الاختبار وتم تسجيل ذلك.")),
            Event::PrintScreen | Event::Snip => banner(&app, "Screenshots are blocked during the exam. This has been recorded. / تصوير الشاشة ممنوع أثناء الاختبار وتم تسجيل ذلك."),
            Event::Copy => banner(&app, "Copying is blocked during the exam. / النسخ ممنوع أثناء الاختبار."),
            Event::CannotClose(n) => {
                #[cfg(windows)]
                {
                    let hwnd = hwnd_of(&app);
                    let msg = format!("{n} can record the screen and Windows did not let the app close it, so the exam has been closed. Close {n}, then open the exam again.\n\nلم يتمكن التطبيق من إغلاق {n}، لذلك أُغلق الاختبار. أغلق البرنامج ثم افتح الاختبار مرة أخرى.");
                    dialog(|| lockdown::tell(hwnd, TITLE, &msg));
                }
                leave_exam(&app);
            }
            Event::Remote => leave_exam(&app),
        }
        let now = Instant::now();
        if last.get(kind).map(|t| now.duration_since(*t) < Duration::from_secs(20)).unwrap_or(false) {
            continue;
        }
        last.insert(kind, now);
        report(&app, kind);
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
  function stop(e) { if (inExam()) { e.preventDefault(); return false; } }
  ["copy", "cut", "paste", "contextmenu", "selectstart"].forEach(function (t) {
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
        WindowEvent::Focused(false) if IN_EXAM.load(Ordering::SeqCst) && !DIALOG.load(Ordering::SeqCst) => {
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
        .invoke_handler(tauri::generate_handler![check_updates, hardware, device_proof])
        .setup(|app| {
            let _ = APP.set(app.handle().clone());
            let rx = lockdown::events();
            let h = app.handle().clone();
            std::thread::spawn(move || report_events(h, rx));
            build_main_window(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Alphavito Academy");
}
