// Android: the parts of the app that Android itself does, in ExamLockPlugin.kt
// (gen/android/app/src/main/java/com/alphavito/academy/ExamLockPlugin.kt).
//
// - Identity: a SHA-256 hash of the Android ID (a number Android gives this app on this phone; it stays
//   the same when the app is reinstalled with the same signature and changes after a factory reset),
//   the maker and the model. Only the hash leaves the phone.
// - Security key: an ECDSA P-256 key made by Android's key store, in the phone's security chip
//   (StrongBox or the trusted environment) where it has one. It cannot be exported.
// - Exam lock: see ExamLockPlugin.setExam.
// - Updates: android.json in the latest release of the downloads repository names the newest APK;
//   a newer one is downloaded and handed to Android's installer, which installs it only if it is
//   signed with the same Alphavito key as the installed app.

use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Wry};

struct Lock(PluginHandle<Wry>);

/// The Android URL of the update description (an Alphavito-signed APK must be the same app).
const UPDATE_JSON: &str =
    "https://github.com/abdallahmmabdelrahman-ops/alphavito-academy-downloads/releases/latest/download/android.json";
/// Update APKs are only downloaded from this release folder.
const UPDATE_PREFIX: &str = "https://github.com/abdallahmmabdelrahman-ops/alphavito-academy-downloads/releases/download/";

pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("examlock")
        .setup(|app, api| {
            let handle = api.register_android_plugin("com.alphavito.academy", "ExamLockPlugin")?;
            app.manage(Lock(handle));
            Ok(())
        })
        .build()
}

/// Runs a command of ExamLockPlugin and waits for its answer. Never call it on the main thread.
fn call(app: &AppHandle, cmd: &str, payload: serde_json::Value) -> Result<serde_json::Value, String> {
    use tauri::plugin::mobile::PluginInvokeError;
    app.state::<Lock>()
        .0
        .run_mobile_plugin::<serde_json::Value>(cmd, payload)
        .map_err(|e| match e {
            PluginInvokeError::InvokeRejected(r) => r.message.unwrap_or_else(|| "Android refused.".into()),
            e => e.to_string(),
        })
}

fn text(v: &serde_json::Value, key: &str) -> Result<String, String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("Android did not return {key}."))
}

pub fn hardware_hash(app: &AppHandle) -> Result<String, String> {
    let v = call(app, "deviceId", serde_json::json!({}))?;
    let id = text(&v, "id")?;
    let maker = text(&v, "maker")?;
    let model = text(&v, "model")?;
    if id.trim().is_empty() {
        return Err("Android did not give this phone's ID.".into());
    }
    Ok(super::sha256_hex(&format!(
        "alphavito-academy-android|{}|{}|{}",
        id.trim().to_uppercase(),
        maker.trim().to_uppercase(),
        model.trim().to_uppercase()
    )))
}

/// Signs the academy's challenge with this phone's key. Same message and format as Windows and macOS:
/// the uncompressed public key (04 x y) and the raw signature (r s), both in hex.
pub fn device_proof(app: &AppHandle, chal: &str, hw: &str) -> Result<serde_json::Value, String> {
    let v = call(app, "sign", serde_json::json!({ "message": format!("alphavito-app-v1|{chal}|{hw}") }))?;
    let public = text(&v, "pub")?;
    let sig = text(&v, "sig")?;
    let store = text(&v, "store")?;
    let hex = |s: &str, n: usize| s.len() == n && s.chars().all(|c| c.is_ascii_hexdigit());
    if !hex(&public, 130) || !public.starts_with("04") || !hex(&sig, 128) || (store != "tpm" && store != "file") {
        return Err("Android returned a key in an unexpected form.".into());
    }
    Ok(serde_json::json!({ "pub": public, "sig": sig, "store": store }))
}

/// Ok(false) when the app is up to date. When a newer APK exists it is downloaded and Android's
/// installer is opened; the app then returns an error worded for the person (the installer replaces
/// and restarts the app, or the person presses Try again).
pub fn check_update(app: &AppHandle, version: &str) -> Result<bool, String> {
    let v = call(app, "checkUpdate", serde_json::json!({ "version": version, "json": UPDATE_JSON, "prefix": UPDATE_PREFIX }))?;
    Ok(v.get("installing").and_then(|x| x.as_bool()).unwrap_or(false))
}

/// Starts or ends the exam lock. Runs in the background because it may wait for the person.
pub fn set_exam(app: &AppHandle, on: bool, left_js: &str, capture_js: &str) {
    let app = app.clone();
    let payload = serde_json::json!({
        "on": on,
        "leftJs": left_js,
        "captureJs": capture_js,
        "home": format!("https://{}/", super::SITE_HOST),
    });
    std::thread::spawn(move || {
        let _ = call(&app, "setExam", payload);
    });
}
