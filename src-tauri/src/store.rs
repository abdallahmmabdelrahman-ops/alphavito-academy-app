// Microsoft Store copies of the Windows app.
//
// The same program is shipped two ways: the signed .exe installer from the academy website (it updates
// itself from the downloads repository, see install_update in lib.rs) and an MSIX package in the
// Microsoft Store (Microsoft signs it, so Smart App Control and SmartScreen let it run). A Store copy
// must update through the Store, so on start it asks the Store for a newer version and installs it
// before the academy opens, exactly as the installer copy forces its own updates.

use windows::ApplicationModel::{Package, PackageSignatureKind};
use windows::core::Interface;
use windows::Services::Store::{StoreContext, StorePackageUpdateState};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::IInitializeWithWindow;

/// How this copy of the app was installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Install {
    /// The .exe installer from the academy website (not packaged).
    Installer,
    /// An MSIX package from the Microsoft Store (signed by the Store).
    Store,
    /// An MSIX package signed by someone else: a test build installed by hand.
    TestPackage,
}

pub fn install() -> Install {
    match Package::Current().and_then(|p| p.SignatureKind()) {
        Ok(PackageSignatureKind::Store) => Install::Store,
        Ok(_) => Install::TestPackage,
        Err(_) => Install::Installer,
    }
}

/// Asks the Microsoft Store for a newer version of this app and installs it. Returns true when an
/// update was installed (Windows closes the app to finish it), false when the app is up to date.
/// Blocking: call it off the main thread. `owner` is the app window, so the Store's own progress and
/// permission boxes appear in front of it.
pub fn update(owner: isize) -> Result<bool, String> {
    let ctx = StoreContext::GetDefault().map_err(|e| e.message().to_string())?;
    // A desktop app must tell the Store which window owns its dialogs.
    if owner != 0 {
        if let Ok(init) = ctx.cast::<IInitializeWithWindow>() {
            let _ = unsafe { init.Initialize(HWND(owner as _)) };
        }
    }
    let updates = ctx
        .GetAppAndOptionalStorePackageUpdatesAsync()
        .and_then(|op| op.get())
        .map_err(|e| e.message().to_string())?;
    if updates.Size().map_err(|e| e.message().to_string())? == 0 {
        return Ok(false);
    }
    let result = ctx
        .RequestDownloadAndInstallStorePackageUpdatesAsync(&updates)
        .and_then(|op| op.get())
        .map_err(|e| e.message().to_string())?;
    match result.OverallState().map_err(|e| e.message().to_string())? {
        StorePackageUpdateState::Completed => Ok(true),
        StorePackageUpdateState::Canceled => Err("USER:The app must be updated before you can continue. Press Try again and allow the Microsoft Store to update it. / يجب تحديث التطبيق قبل المتابعة. اضغط Try again واسمح لمتجر Microsoft بتحديثه.".into()),
        s => Err(format!("USER:The Microsoft Store could not update the app ({s:?}). Press Try again, or update Alphavito Academy in the Microsoft Store app. / تعذّر على متجر Microsoft تحديث التطبيق. اضغط Try again أو حدّث التطبيق من متجر Microsoft.")),
    }
}
