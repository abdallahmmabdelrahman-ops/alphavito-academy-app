// Alphavito Academy app (Windows, macOS and Android).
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
// 7. The same app runs on macOS (see the macOS parts of lockdown.rs): there the hardware identity is
//    the Mac's serial number and hardware UUID, the security key lives in the login keychain, and
//    blocking the keyboard needs the person's permission under Accessibility.
// 8. On Android (see android.rs and gen/android/app/src/main/java/com/alphavito/academy/ExamLockPlugin.kt)
//    the identity is a hash of the Android ID (unique to this app on this phone), the security key is
//    made by Android's key store (in the phone's security chip where it has one) and cannot be exported,
//    and the exam window is hidden from screenshots and recording, pinned to the screen, and leaving it
//    is reported. Updates are APK files that Android installs only if they carry the same signature.

// Android shares this file but not the Windows and macOS lock, so some parts are unused there.
#![cfg_attr(target_os = "android", allow(dead_code, unused_imports, unused_variables))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

mod lockdown;
#[cfg(windows)]
mod store;
#[cfg(target_os = "android")]
mod android;

use sha2::{Digest, Sha256};
use tauri::webview::PageLoadEvent;
#[cfg(not(target_os = "macos"))]
use tauri::window::Color;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
#[cfg(desktop)]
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
/// True once the academy itself is on screen, after the app's own opening page.
#[cfg(not(target_os = "macos"))]
static OPENED: AtomicBool = AtomicBool::new(false);
/// True while the app's own exam-start message is on screen (it takes focus from the exam window).
static DIALOG: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "macos")]
fn user_agent() -> String {
    format!(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15 AlphavitoAcademy/{VERSION}"
    )
}

#[cfg(target_os = "android")]
fn user_agent() -> String {
    format!(
        "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36 AlphavitoAcademy/{VERSION}"
    )
}

#[cfg(not(any(target_os = "macos", target_os = "android")))]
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

/// The Mac's serial number + its hardware UUID (IOPlatformUUID), hashed.
#[cfg(target_os = "macos")]
fn hardware_hash() -> Result<String, String> {
    let out = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .map_err(|_| "This Mac's hardware identity could not be read.".to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let value = |key: &str| {
        text.lines()
            .find(|l| l.contains(&format!("\"{key}\"")))
            .and_then(|l| l.split('=').nth(1))
            .map(|v| v.trim().trim_matches('"').trim().to_string())
            .unwrap_or_default()
    };
    let (serial, uuid) = (value("IOPlatformSerialNumber"), value("IOPlatformUUID"));
    if serial.is_empty() && uuid.is_empty() {
        return Err("This Mac's hardware identity could not be read.".into());
    }
    Ok(sha256_hex(&format!("alphavito-academy-mac|{}|{}", serial.to_uppercase(), uuid.to_uppercase())))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "android")))]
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

/// The Mac's security key: an ECDSA P-256 key made by macOS in the login keychain, marked as not
/// exportable, so the private half never leaves the keychain. Only this app may use it without
/// asking. (Apple's Secure Enclave chip needs an Apple provisioning profile; see the README.)
#[cfg(target_os = "macos")]
mod devkey {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::data::CFData;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use core_foundation_sys::base::{CFRelease, CFTypeRef, OSStatus};
    use core_foundation_sys::data::CFDataRef;
    use core_foundation_sys::dictionary::CFDictionaryRef;
    use core_foundation_sys::error::CFErrorRef;
    use core_foundation_sys::string::CFStringRef;
    use std::ffi::c_void;

    type SecKeyRef = *mut c_void;

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        static kSecClass: CFStringRef;
        static kSecClassKey: CFStringRef;
        static kSecAttrKeyClass: CFStringRef;
        static kSecAttrKeyClassPrivate: CFStringRef;
        static kSecAttrKeyType: CFStringRef;
        static kSecAttrKeyTypeECSECPrimeRandom: CFStringRef;
        static kSecAttrKeySizeInBits: CFStringRef;
        static kSecAttrLabel: CFStringRef;
        static kSecAttrIsPermanent: CFStringRef;
        static kSecAttrIsExtractable: CFStringRef;
        static kSecPrivateKeyAttrs: CFStringRef;
        static kSecReturnRef: CFStringRef;
        static kSecMatchLimit: CFStringRef;
        static kSecMatchLimitOne: CFStringRef;
        static kSecKeyAlgorithmECDSASignatureMessageX962SHA256: CFStringRef;
        fn SecItemCopyMatching(query: CFDictionaryRef, result: *mut CFTypeRef) -> OSStatus;
        fn SecKeyCreateRandomKey(parameters: CFDictionaryRef, error: *mut CFErrorRef) -> SecKeyRef;
        fn SecKeyCopyPublicKey(key: SecKeyRef) -> SecKeyRef;
        fn SecKeyCopyExternalRepresentation(key: SecKeyRef, error: *mut CFErrorRef) -> CFDataRef;
        fn SecKeyCreateSignature(key: SecKeyRef, algorithm: CFStringRef, data: CFDataRef, error: *mut CFErrorRef) -> CFDataRef;
    }

    const KEY_LABEL: &str = "Alphavito Academy device key v1";
    const NOT_FOUND: OSStatus = -25300; // errSecItemNotFound

    fn s(k: CFStringRef) -> CFType {
        unsafe { CFString::wrap_under_get_rule(k) }.as_CFType()
    }

    fn release_error(e: CFErrorRef) {
        if !e.is_null() {
            unsafe { CFRelease(e as CFTypeRef) };
        }
    }

    pub struct Key(SecKeyRef);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0 as CFTypeRef) };
        }
    }

    fn open() -> Result<Option<Key>, String> {
        let query = unsafe {
            CFDictionary::from_CFType_pairs(&[
                (s(kSecClass), s(kSecClassKey)),
                (s(kSecAttrKeyClass), s(kSecAttrKeyClassPrivate)),
                (s(kSecAttrKeyType), s(kSecAttrKeyTypeECSECPrimeRandom)),
                (s(kSecAttrLabel), CFString::new(KEY_LABEL).as_CFType()),
                (s(kSecReturnRef), CFBoolean::true_value().as_CFType()),
                (s(kSecMatchLimit), s(kSecMatchLimitOne)),
            ])
        };
        let mut out: CFTypeRef = std::ptr::null();
        let r = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &mut out) };
        match r {
            0 if !out.is_null() => Ok(Some(Key(out as SecKeyRef))),
            NOT_FOUND => Ok(None),
            0 => Ok(None),
            e => Err(format!("The Mac keychain did not answer ({e}). Unlock the Mac and try again.")),
        }
    }

    fn create() -> Result<Key, String> {
        let private = unsafe {
            CFDictionary::from_CFType_pairs(&[
                (s(kSecAttrIsPermanent), CFBoolean::true_value().as_CFType()),
                (s(kSecAttrIsExtractable), CFBoolean::false_value().as_CFType()),
                (s(kSecAttrLabel), CFString::new(KEY_LABEL).as_CFType()),
            ])
        };
        let params = unsafe {
            CFDictionary::from_CFType_pairs(&[
                (s(kSecAttrKeyType), s(kSecAttrKeyTypeECSECPrimeRandom)),
                (s(kSecAttrKeySizeInBits), CFNumber::from(256i32).as_CFType()),
                (s(kSecPrivateKeyAttrs), private.as_CFType()),
            ])
        };
        let mut err: CFErrorRef = std::ptr::null_mut();
        let k = unsafe { SecKeyCreateRandomKey(params.as_concrete_TypeRef(), &mut err) };
        release_error(err);
        if k.is_null() {
            return Err("Could not create this Mac's security key in the keychain.".into());
        }
        Ok(Key(k))
    }

    /// Opens this Mac's key, creating it on first use.
    pub fn load() -> Result<Key, String> {
        if let Some(k) = open()? {
            return Ok(k);
        }
        create()
    }

    /// Turns a DER ECDSA signature (SEQUENCE { INTEGER r, INTEGER s }) into r || s (64 bytes).
    pub(crate) fn der_to_raw(der: &[u8]) -> Option<Vec<u8>> {
        fn int(b: &[u8]) -> Option<(&[u8], &[u8])> {
            if b.len() < 2 || b[0] != 0x02 {
                return None;
            }
            let n = b[1] as usize;
            if n > 33 || b.len() < 2 + n {
                return None;
            }
            Some((&b[2..2 + n], &b[2 + n..]))
        }
        if der.len() < 2 || der[0] != 0x30 || der[1] as usize != der.len() - 2 {
            return None;
        }
        let (r, rest) = int(&der[2..])?;
        let (s, rest) = int(rest)?;
        if !rest.is_empty() {
            return None;
        }
        let mut out = vec![0u8; 64];
        for (v, at) in [(r, 0usize), (s, 32usize)] {
            let v = if v.len() == 33 && v[0] == 0 { &v[1..] } else { v };
            if v.len() > 32 {
                return None;
            }
            out[at + 32 - v.len()..at + 32].copy_from_slice(v);
        }
        Some(out)
    }

    impl Key {
        pub fn store(&self) -> &'static str {
            "file"
        }

        /// The public key as an uncompressed P-256 point: 04 || X || Y (65 bytes).
        pub fn public(&self) -> Result<Vec<u8>, String> {
            unsafe {
                let p = SecKeyCopyPublicKey(self.0);
                if p.is_null() {
                    return Err("Could not read the public key.".into());
                }
                let mut err: CFErrorRef = std::ptr::null_mut();
                let d = SecKeyCopyExternalRepresentation(p, &mut err);
                release_error(err);
                CFRelease(p as CFTypeRef);
                if d.is_null() {
                    return Err("Could not read the public key.".into());
                }
                let v = CFData::wrap_under_create_rule(d).bytes().to_vec();
                if v.len() != 65 || v[0] != 4 {
                    return Err("Could not read the public key.".into());
                }
                Ok(v)
            }
        }

        /// ECDSA P-256 / SHA-256 signature, r || s (64 bytes).
        pub fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, String> {
            let data = CFData::from_buffer(msg);
            let mut err: CFErrorRef = std::ptr::null_mut();
            let sig = unsafe {
                SecKeyCreateSignature(self.0, kSecKeyAlgorithmECDSASignatureMessageX962SHA256, data.as_concrete_TypeRef(), &mut err)
            };
            release_error(err);
            if sig.is_null() {
                return Err("Could not sign with this Mac's security key. If the Mac asked for your password, choose Always Allow.".into());
            }
            let der = unsafe { CFData::wrap_under_create_rule(sig) }.bytes().to_vec();
            der_to_raw(&der).ok_or_else(|| "Could not sign with this Mac's security key.".to_string())
        }
    }
}

/// Signs the academy's one-time challenge with this computer's key.
#[cfg(any(windows, target_os = "macos"))]
fn device_proof_blocking(chal: String, hw: String) -> Result<serde_json::Value, String> {
    let key = devkey::load()?;
    let public = key.public()?;
    let sig = key.sign(format!("alphavito-app-v1|{chal}|{hw}").as_bytes())?;
    Ok(serde_json::json!({ "pub": hex::encode(public), "sig": hex::encode(sig), "store": key.store() }))
}

#[cfg(not(any(windows, target_os = "macos", target_os = "android")))]
fn device_proof_blocking(_chal: String, _hw: String) -> Result<serde_json::Value, String> {
    Err("The security key is only available on Windows, macOS and Android.".into())
}

// ---------- updates ----------

/// Returns true when an update was installed (the app then restarts into the new version).
#[cfg(desktop)]
async fn install_update(app: &AppHandle) -> Result<bool, String> {
    // A Microsoft Store copy updates through the Store, still before the academy opens. A test
    // package installed by hand is not in the Store and is not updated.
    #[cfg(windows)]
    match store::install() {
        store::Install::Store => {
            let owner = hwnd_of(app);
            if owner == 0 {
                return Err("The app window is not ready.".into());
            }
            set_status(app, "Checking the Microsoft Store for updates…");
            let handle = app.clone();
            let updated = tauri::async_runtime::spawn_blocking(move || store::update(&handle, owner))
                .await
                .map_err(|e| e.to_string())??;
            if updated {
                // Windows usually closes the app itself to finish the update; if it has not, close it
                // so the next start runs the new version.
                set_status(app, "Update installed. Open Alphavito Academy again from the Start menu. / تم تثبيت التحديث. افتح Alphavito Academy مرة أخرى من قائمة ابدأ.");
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.eval("window.avKeepStatus = true");
                }
                let a = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(6));
                    a.exit(0);
                });
            }
            return Ok(updated);
        }
        store::Install::TestPackage => {
            // Only the separately compiled CI test artifact may skip Store updates.
            #[cfg(feature = "store-test")]
            return Ok(false);
            #[cfg(not(feature = "store-test"))]
            return Err("USER:This package is not signed by the Microsoft Store. Install Alphavito Academy from its official Store page.".into());
        }
        store::Install::Installer => {
            #[cfg(feature = "store-build")]
            return Err("USER:This Store build must be installed through the Microsoft Store.".into());
        }
    }
    // HTTPS only, signature checked against the Alphavito update key, newer versions only.
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    match updater.check().await {
        Ok(Some(update)) => {
            let version = update.version.replace(|c: char| !(c.is_ascii_alphanumeric() || c == '.'), "");
            set_status(app, &format!("Installing update {version}… / جارٍ تثبيت التحديث {version}…"));
            // `download` checks the file's signature against the Alphavito update key.
            let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
            #[cfg(windows)]
            {
                run_windows_installer(app, &version, &bytes)?;
                Ok(true)
            }
            #[cfg(not(windows))]
            {
                update.install(bytes).map_err(|e| e.to_string())?;
                app.restart();
            }
        }
        Ok(None) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

fn set_status(app: &AppHandle, text: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.eval(&format!("window.setStatus && setStatus({})", serde_json::Value::from(text)));
    }
}

/// Starts the signed update installer with Windows' permission prompt and then closes the app; the
/// installer reopens it when it has finished.
///
/// The updater plugin starts the installer and closes the app at once. The installer needs
/// administrator rights (it installs for every user of the computer), and because the app is gone
/// by then, Windows shows its permission box without focus, often only as a flashing taskbar icon:
/// people never see it, nothing is installed, and the next start does the same. Here the app asks
/// for the permission itself, from its own window, and waits for the answer: the box appears in
/// front, and if the person chooses No the app says so and stays open.
#[cfg(windows)]
fn run_windows_installer(app: &AppHandle, version: &str, bytes: &[u8]) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_CANCELLED};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    if bytes.len() < 2 || &bytes[..2] != b"MZ" {
        return Err("The update file is not a Windows installer.".into());
    }
    let dir = std::env::temp_dir().join(format!("alphavito-academy-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("Alphavito Academy {version} setup.exe"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;

    set_status(
        app,
        "Windows will ask for permission to install the update: choose Yes. The app reopens by itself when it is done. / سيطلب ويندوز الإذن لتثبيت التحديث: اختر Yes (نعم). سيُعاد فتح التطبيق تلقائيًا بعد الانتهاء.",
    );
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_focus();
    }

    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let verb = wide(std::ffi::OsStr::new("runas"));
    let file = wide(path.as_os_str());
    // /P passive (progress bar only), /UPDATE update mode, /R reopen the app when done.
    let params = wide(std::ffi::OsStr::new("/P /UPDATE /R"));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOASYNC;
    info.hwnd = hwnd_of(app) as _;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.nShow = SW_SHOWNORMAL as i32;
    // Returns once the person has answered the permission box and the installer has started.
    let ok = unsafe { ShellExecuteExW(&mut info) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        let _ = std::fs::remove_dir_all(&dir);
        if err == ERROR_CANCELLED {
            return Err("USER:The update was not installed because No was chosen in Windows' permission box. Press Try again and choose Yes. / لم يُثبَّت التحديث لأنه تم اختيار No في نافذة الإذن. اضغط Try again واختر Yes.".into());
        }
        return Err(format!("USER:The update installer could not start (Windows error {err}). Press Try again, or install the app again from the academy website."));
    }
    // The installer closes any running copy itself, but leave first so it can replace the files.
    std::process::exit(0);
}

// ---------- commands for the local start-up page ----------
// The start-up page (and only it: the academy website gets no access to these) checks for updates,
// asks for the hardware hash and then calls the academy's /app/hello itself.

/// Installs a newer signed release if there is one; the app then restarts into it.
#[tauri::command]
async fn check_updates(app: AppHandle) -> Result<bool, String> {
    #[cfg(desktop)]
    return install_update(&app).await;
    // Android: a newer APK is downloaded and handed to Android's installer (see android.rs).
    #[cfg(target_os = "android")]
    return tauri::async_runtime::spawn_blocking(move || android::check_update(&app, VERSION))
        .await
        .map_err(|e| e.to_string())?;
}

/// The hashed hardware identity of this computer, and the app version.
#[tauri::command]
async fn hardware(app: AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(not(target_os = "android"))]
    let _ = &app;
    #[cfg(not(target_os = "android"))]
    let hw = tauri::async_runtime::spawn_blocking(hardware_hash)
        .await
        .map_err(|e| e.to_string())??;
    #[cfg(target_os = "android")]
    let hw = tauri::async_runtime::spawn_blocking(move || android::hardware_hash(&app))
        .await
        .map_err(|e| e.to_string())??;
    Ok(serde_json::json!({ "hw": hw, "ver": VERSION }))
}

/// Signs the academy's one-time challenge with this computer's security key (created on first use).
#[tauri::command]
async fn device_proof(app: AppHandle, chal: String, hw: String) -> Result<serde_json::Value, String> {
    if chal.len() > 200 || !chal.chars().all(|c| c.is_ascii_hexdigit() || c == '~') || hw.len() != 64 || !hw.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Bad challenge from the academy.".into());
    }
    #[cfg(not(target_os = "android"))]
    let _ = &app;
    #[cfg(not(target_os = "android"))]
    return tauri::async_runtime::spawn_blocking(move || device_proof_blocking(chal, hw))
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "android")]
    return tauri::async_runtime::spawn_blocking(move || android::device_proof(&app, &chal, &hw))
        .await
        .map_err(|e| e.to_string())?;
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

/// macOS: mark the window as not shareable (NSWindow.sharingType = none). macOS screenshots and
/// older capture methods then leave it out; recorders that use Apple's newer ScreenCaptureKit on
/// macOS 15.4 and later may still record it, which is why capture programs are also closed.
#[cfg(target_os = "macos")]
fn set_capture_block(w: &WebviewWindow, on: bool) {
    let w2 = w.clone();
    let _ = w.run_on_main_thread(move || {
        if let Ok(ns) = w2.ns_window() {
            let ns = ns as *mut objc2::runtime::AnyObject;
            if !ns.is_null() {
                // NSWindowSharingNone = 0, NSWindowSharingReadOnly = 1 (the default)
                let t: usize = if on { 0 } else { 1 };
                unsafe {
                    let _: () = objc2::msg_send![ns, setSharingType: t];
                }
            }
        }
    });
}

#[cfg(not(any(windows, target_os = "macos")))]
#[allow(dead_code)]
fn set_capture_block(_w: &WebviewWindow, _on: bool) {}

/// macOS kiosk mode: the Dock and the menu bar are hidden, and macOS itself turns off Command-Tab,
/// Force Quit, log out / restart and Hide. The window covers the whole screen. (macOS full-screen
/// mode is not used: it puts the window in its own Space, which cannot be combined with these.)
#[cfg(target_os = "macos")]
fn set_kiosk(w: &WebviewWindow, on: bool) {
    const HIDE_DOCK: usize = 1 << 1;
    const HIDE_MENU_BAR: usize = 1 << 3;
    const DISABLE_APPLE_MENU: usize = 1 << 4;
    const DISABLE_PROCESS_SWITCHING: usize = 1 << 5;
    const DISABLE_FORCE_QUIT: usize = 1 << 6;
    const DISABLE_SESSION_TERMINATION: usize = 1 << 7;
    const DISABLE_HIDE_APPLICATION: usize = 1 << 8;
    let opts: usize = if on {
        HIDE_DOCK | HIDE_MENU_BAR | DISABLE_APPLE_MENU | DISABLE_PROCESS_SWITCHING | DISABLE_FORCE_QUIT
            | DISABLE_SESSION_TERMINATION | DISABLE_HIDE_APPLICATION
    } else {
        0
    };
    let _ = w.run_on_main_thread(move || unsafe {
        use objc2::runtime::AnyObject;
        let app: *mut AnyObject = objc2::msg_send![objc2::class!(NSApplication), sharedApplication];
        if !app.is_null() {
            let _: () = objc2::msg_send![app, setPresentationOptions: opts];
        }
    });
    if on {
        let _ = w.unmaximize();
        let _ = w.set_decorations(false);
        if let Ok(Some(m)) = w.current_monitor() {
            let _ = w.set_position(*m.position());
            let _ = w.set_size(*m.size());
        }
    } else {
        let _ = w.set_decorations(true);
    }
}

fn set_exam_mode(w: &WebviewWindow, on: bool) {
    if IN_EXAM.swap(on, Ordering::SeqCst) == on {
        return;
    }
    // Android: the exam lock is done by Android itself (see android.rs).
    #[cfg(target_os = "android")]
    {
        lockdown::set_active(on);
        android::set_exam(w.app_handle(), on, LEFT_EXAM_JS, &report_js("capture"));
        return;
    }
    #[cfg(desktop)]
    set_exam_mode_desktop(w, on);
}

#[cfg(desktop)]
fn set_exam_mode_desktop(w: &WebviewWindow, on: bool) {
    set_capture_block(w, on);
    let _ = w.set_always_on_top(on);
    #[cfg(target_os = "macos")]
    set_kiosk(w, on);
    #[cfg(not(target_os = "macos"))]
    let _ = w.set_fullscreen(on);
    lockdown::set_active(on);
    #[cfg(any(windows, target_os = "macos"))]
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

// ---------- exam start checks (Windows and macOS) ----------

const TITLE: &str = "Alphavito Academy";
#[cfg(target_os = "macos")]
const OS: (&str, &str) = ("macOS", "نظام macOS");
#[cfg(not(target_os = "macos"))]
const OS: (&str, &str) = ("Windows", "ويندوز");

#[cfg(windows)]
fn hwnd_of(app: &AppHandle) -> isize {
    app.get_webview_window("main").and_then(|w| w.hwnd().ok()).map(|h| h.0 as isize).unwrap_or(0)
}

/// OK / Cancel question in front of the exam window. True for OK.
#[cfg(windows)]
fn ask(app: &AppHandle, text: &str) -> bool {
    lockdown::ask(hwnd_of(app), TITLE, text)
}

#[cfg(windows)]
fn tell(app: &AppHandle, text: &str) {
    lockdown::tell(hwnd_of(app), TITLE, text)
}

#[cfg(target_os = "macos")]
fn ask(app: &AppHandle, text: &str) -> bool {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    app.dialog()
        .message(text)
        .title(TITLE)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancel)
        .blocking_show()
}

#[cfg(target_os = "macos")]
fn tell(app: &AppHandle, text: &str) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
    let _ = app
        .dialog()
        .message(text)
        .title(TITLE)
        .kind(MessageDialogKind::Error)
        .buttons(MessageDialogButtons::Ok)
        .blocking_show();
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
#[cfg(any(windows, target_os = "macos"))]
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

#[cfg(target_os = "macos")]
fn virtual_machine() -> Option<String> {
    lockdown::virtual_machine()
}

#[cfg(windows)]
const REMOTE_MSG: &str = "The exam cannot be taken over Remote Desktop. Sit the exam at the computer itself.\n\nلا يمكن أداء الاختبار عبر سطح المكتب البعيد. أدِّ الاختبار على الجهاز نفسه.";
#[cfg(target_os = "macos")]
const REMOTE_MSG: &str = "The exam cannot be taken while someone is connected to this Mac with Screen Sharing or Remote Management. End that connection, then open the exam again.\n\nلا يمكن أداء الاختبار أثناء اتصال أي شخص بهذا الجهاز عبر مشاركة الشاشة أو الإدارة عن بُعد. أنهِ الاتصال ثم افتح الاختبار مرة أخرى.";

#[cfg(any(windows, target_os = "macos"))]
fn exam_start_checks(app: AppHandle, gen: u64) {
    let same = || lockdown::active() && lockdown::generation() == gen;

    if lockdown::remote_session() {
        report(&app, "capture");
        dialog(|| tell(&app, REMOTE_MSG));
        if same() {
            leave_exam(&app);
        }
        return;
    }
    if let Some(vm) = virtual_machine() {
        report(&app, "capture");
        let msg = format!("The exam cannot be taken in a virtual machine ({vm}). Use your own computer.\n\nلا يمكن أداء الاختبار داخل جهاز افتراضي. استخدم جهازك الفعلي.");
        dialog(|| tell(&app, &msg));
        if same() {
            leave_exam(&app);
        }
        return;
    }
    if !same() {
        return;
    }

    // macOS blocks keys for an app only after the person allows it under Accessibility.
    #[cfg(target_os = "macos")]
    if !lockdown::keyboard_blocked() && !(lockdown::keyboard_allowed(false) && lockdown::keyboard_on()) {
        dialog(|| tell(&app, "To protect the exam, macOS must allow Alphavito Academy to block the keyboard.\n\n\
            Open System Settings → Privacy & Security → Accessibility, switch Alphavito Academy on (enter your Mac password if asked), then open the exam again.\n\n\
            لحماية الاختبار يجب أن يسمح macOS لتطبيق Alphavito Academy بالتحكم في لوحة المفاتيح. افتح إعدادات النظام ← الخصوصية والأمان ← تسهيلات الاستخدام، وفعّل Alphavito Academy، ثم افتح الاختبار مرة أخرى."));
        if same() {
            leave_exam(&app);
        }
        // Adds the app to the Accessibility list (switched off) and opens that page.
        lockdown::keyboard_allowed(true);
        lockdown::open_accessibility_settings();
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
        #[cfg(target_os = "macos")]
        let what = ("These programs (web browsers included) can record or share the screen and must be closed for the exam",
            "هذه البرامج (ومنها متصفحات الإنترنت) يمكنها تسجيل الشاشة أو مشاركتها ويجب إغلاقها أثناء الاختبار");
        #[cfg(not(target_os = "macos"))]
        let what = ("These programs can record or share the screen and must be closed for the exam",
            "هذه البرامج يمكنها تسجيل الشاشة أو مشاركتها ويجب إغلاقها أثناء الاختبار");
        let msg = format!(
            "{}:\n\n{list}\n\n\
             You can close them yourself and then press OK, or press OK and the app closes them now (save your work in them first). \
             Cancel leaves the exam. Any of them opened during the exam is closed again.\n\n\
             {}. يمكنك إغلاقها بنفسك ثم الضغط على OK، أو اضغط OK ليغلقها التطبيق الآن (احفظ عملك فيها أولًا). اضغط Cancel لمغادرة الاختبار. وأي برنامج منها يُفتح أثناء الاختبار يُغلق مرة أخرى.",
            what.0, what.1
        );
        let ok = dialog(|| ask(&app, &msg));
        if !same() {
            return;
        }
        if !ok {
            return leave_exam(&app);
        }
        let stuck = lockdown::close(&must);
        if !stuck.is_empty() {
            let msg = format!(
                "{} did not let the app close: {}. Close it yourself (or restart the computer), then open the exam again.\n\n\
                 لم يسمح {} للتطبيق بإغلاق البرنامج. أغلقه بنفسك أو أعد تشغيل الجهاز، ثم افتح الاختبار مرة أخرى.",
                OS.0,
                stuck.join(", "),
                OS.1
            );
            dialog(|| tell(&app, &msg));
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
        let _ = w.eval(&report_js(kind));
    }
}

/// The script that reports a security event of this kind from the exam page.
fn report_js(kind: &str) -> String {
    format!(
        "(function(){{try{{if(location.hostname!=='{SITE_HOST}')return;fetch('/security/event',{{method:'POST',credentials:'same-origin',headers:{{'Content-Type':'application/json'}},body:JSON.stringify({{kind:'{kind}',page:'exam',tz:Intl.DateTimeFormat().resolvedOptions().timeZone||''}})}});}}catch(e){{}}}})();"
    )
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
                #[cfg(any(windows, target_os = "macos"))]
                {
                    let msg = format!("{n} can record the screen and {} did not let the app close it, so the exam has been closed. Close {n}, then open the exam again.\n\nلم يتمكن التطبيق من إغلاق {n}، لذلك أُغلق الاختبار. أغلق البرنامج ثم افتح الاختبار مرة أخرى.", OS.0);
                    dialog(|| tell(&app, &msg));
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

#[cfg_attr(target_os = "android", allow(dead_code))]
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
  st.textContent = "@media print { html { display: none !important; } }" +
    (inExam() ? " body { -webkit-user-select: none; user-select: none; -webkit-touch-callout: none; }" +
      " input, textarea { -webkit-user-select: text; user-select: text; }" : "");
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
    let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()));
    #[cfg(desktop)]
    let builder = builder
        .title("Alphavito Academy")
        .inner_size(1280.0, 800.0)
        .min_inner_size(900.0, 600.0)
        .maximized(true);
    // The opening page is black, so the empty window before it is black too, not a white flash.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.background_color(Color(0x1b, 0x1b, 0x1e, 255));
    let w = builder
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
                    // Back to the usual white behind web pages: a page that sets no colour of its own has black text.
                    #[cfg(not(target_os = "macos"))]
                    if matches!(payload.url().host_str(), Some("tauri.localhost") | Some("localhost")) {
                        OPENED.store(false, Ordering::SeqCst);
                    } else if !OPENED.swap(true, Ordering::SeqCst) {
                        let _ = main.set_background_color(Some(Color(255, 255, 255, 255)));
                    }
                    // On Android the lock (and its "pin this app" step) starts on the exam paper itself, never on a
                    // page that answers a form such as /exam/start: pinning can make Android load the page again,
                    // and it cannot show a form's answer twice (net::ERR_CACHE_MISS).
                    #[cfg(target_os = "android")]
                    let on = payload.url().host_str() == Some(SITE_HOST) && payload.url().path() == "/exam";
                    #[cfg(not(target_os = "android"))]
                    let on = is_exam_url(payload.url());
                    set_exam_mode(&main, on);
                }
            }
        })
        .build()?;

    #[cfg(desktop)]
    {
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
    }
    Ok(w)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init());
    // The exam-start messages on macOS.
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_plugin_dialog::init());
    // The exam lock, security key and updates on Android.
    #[cfg(target_os = "android")]
    let builder = builder.plugin(android::plugin());
    builder
        .invoke_handler(tauri::generate_handler![check_updates, hardware, device_proof])
        .setup(|app| {
            let _ = APP.set(app.handle().clone());
            let rx = lockdown::events();
            let h = app.handle().clone();
            std::thread::spawn(move || report_events(h, rx));
            build_main_window(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running Alphavito Academy")
        .run(|_app, _event| {
            // Leaving with Android's back button: end at once. An ordinary exit also unloads the phone's graphics
            // library while the web view is still using it, and Android then reports that the app crashed.
            #[cfg(target_os = "android")]
            if let tauri::RunEvent::Exit = _event {
                extern "C" {
                    fn _exit(code: i32) -> !;
                }
                unsafe { _exit(0) }
            }
            // Command-Q (or Quit in the Dock menu) during an exam on macOS.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::ExitRequested { api, .. } = _event {
                if IN_EXAM.load(Ordering::SeqCst) {
                    api.prevent_exit();
                }
            }
        });
}
