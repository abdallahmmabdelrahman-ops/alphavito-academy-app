//! The update file that installed Windows apps download (not the one on the website).
//!
//! Apps up to version 1.2.3 start the update file and close at once. The setup file needs
//! administrator rights, and because the app is already gone, Windows' permission box opens without
//! focus, usually only as a blinking taskbar icon: nobody sees it, nothing is installed, and the next
//! start does the same. Those apps cannot be changed any more, but what they download can. This small
//! program holds the signed setup file and needs no rights itself, so it opens in front, says what is
//! about to happen, and asks Windows for the permission from its own window.
//!
//! Apps from version 1.2.4 on ask for the permission themselves and start this file with it: then the
//! setup runs straight away, without another question.
//!
//! Newer versions of Windows also reopen the app behind the other open windows after an update, so that it
//! seems to have closed for good. This program waits for its window and brings it to the front.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win {
    use std::ffi::{OsStr, OsString};
    use std::io::{Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_CANCELLED, HWND};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    static SETUP: &[u8] = include_bytes!(env!("SETUP_EXE"));
    const FILE_SHARE_READ: u32 = 1;
    const TITLE: &str = "Alphavito Academy";

    fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain(Some(0)).collect()
    }

    /// The same message in both languages. Each Arabic line is marked as right-to-left, because the box
    /// itself is left-to-right and would mix up the order of Arabic and English words.
    fn both(english: &str, arabic: &[&str]) -> String {
        let ar: Vec<String> = arabic.iter().map(|l| format!("\u{202B}{l}\u{202C}")).collect();
        format!("{english}\n\n{}", ar.join("\n"))
    }

    /// A message that stays in front of every other window. True when OK (or Try again) was pressed.
    fn say(owner: HWND, text: &str, buttons: MESSAGEBOX_STYLE) -> bool {
        let (t, c) = (wide(text), wide(TITLE));
        let r = unsafe { MessageBoxW(owner, t.as_ptr(), c.as_ptr(), buttons | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND) };
        r == IDOK || r == IDRETRY
    }

    /// A window that is always there, so that Windows' permission box belongs to it and opens in front.
    fn owner() -> HWND {
        unsafe {
            let (class, title) = (wide("STATIC"), wide(TITLE));
            let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_APPWINDOW, class.as_ptr(), title.as_ptr(), WS_POPUP, w / 2, h / 2, 1, 1, 0 as _, 0 as _, 0 as _, std::ptr::null());
            // The app's icon (resource 1, see build.rs) on the taskbar.
            let icon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _);
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
            ShowWindow(hwnd, SW_SHOW);
            hwnd
        }
    }

    /// Starts the setup and waits for its end. `Err` holds the Windows error.
    fn run(setup: &Path, args: &str, verb: &str, hwnd: HWND) -> Result<(), u32> {
        let (verb, file, params) = (wide(verb), wide(setup), wide(args));
        let mut i: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
        i.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS;
        i.hwnd = hwnd;
        i.lpVerb = verb.as_ptr();
        i.lpFile = file.as_ptr();
        i.lpParameters = params.as_ptr();
        i.nShow = SW_SHOWNORMAL;
        if unsafe { ShellExecuteExW(&mut i) } == 0 {
            return Err(unsafe { GetLastError() });
        }
        if !i.hProcess.is_null() {
            unsafe {
                // Our windows must not cover the setup's progress bar.
                ShowWindow(hwnd, SW_HIDE);
                WaitForSingleObject(i.hProcess, INFINITE);
                CloseHandle(i.hProcess);
            }
        }
        Ok(())
    }

    /// Brings a visible window of ours to the front; false when there is none.
    fn raise(class: &str, then: HWND) -> bool {
        let (class, title) = (wide(class), wide(TITLE));
        let w = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
        if w.is_null() || unsafe { IsWindowVisible(w) } == 0 {
            return false;
        }
        unsafe {
            SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            SetWindowPos(w, then, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            SetForegroundWindow(w);
        }
        true
    }

    /// The setup has reopened the app (/R): puts its window in front of the others.
    fn show_app() {
        for _ in 0..60 {
            if raise("Tauri Window", HWND_NOTOPMOST) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
    }

    /// Writes the setup to a new folder. The returned handle stays open until the end: with it, no other
    /// program can change or replace the file between writing it and Windows' permission box.
    fn unpack() -> std::io::Result<(PathBuf, PathBuf, std::fs::File)> {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("alphavito-academy-setup-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let file = dir.join("Alphavito Academy setup.exe");
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).share_mode(FILE_SHARE_READ).open(&file)?;
        f.write_all(SETUP)?;
        f.sync_all()?;
        drop(f); // Windows does not start a file that is open for writing.
        let held = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&file)?;
        let mut now = Vec::new();
        (&held).read_to_end(&mut now)?;
        if now != SETUP {
            return Err(std::io::Error::other("the file was changed"));
        }
        Ok((dir, file, held))
    }

    pub fn main() {
        // The app was opened again while our message still waits: show that one, not a second one.
        if unsafe { IsUserAnAdmin() } == 0 && raise("#32770", HWND_TOPMOST) {
            return;
        }
        // What the app asked for (/P /UPDATE /R ...) goes on to the setup.
        let args = std::env::args_os().skip(1).map(quote).collect::<Vec<_>>().join(" ");
        let (dir, setup, held) = match unpack() {
            Ok(x) => x,
            Err(e) => {
                say(0 as _, &both(&format!("The update could not be unpacked ({e}). Download the app again from the academy website."), &["تعذّر تجهيز التحديث. نزّل التطبيق مرة أخرى من موقع الأكاديمية."]), MB_OK);
                return;
            }
        };
        if unsafe { IsUserAnAdmin() } != 0 {
            if run(&setup, &args, "open", 0 as _).is_ok() && args.contains("/R") {
                show_app();
            }
        } else {
            let hwnd = owner();
            let mut text = both(
                "A new version of Alphavito Academy is ready.\n\nPress OK, then choose Yes when Windows asks for permission. The app opens again by itself.",
                &["يوجد إصدار جديد من تطبيق أكاديمية ألفافيتو.", "اضغط OK (موافق)، ثم اختر Yes (نعم) عندما يطلب Windows الإذن.", "سيُعاد فتح التطبيق تلقائيًا."],
            );
            let mut buttons = MB_OKCANCEL;
            while say(hwnd, &text, buttons) {
                unsafe { SetForegroundWindow(hwnd) };
                match run(&setup, &args, "runas", hwnd) {
                    Ok(()) => {
                        if args.contains("/R") {
                            show_app();
                        }
                        break;
                    }
                    Err(e) => {
                        text = if e == ERROR_CANCELLED {
                            both(
                                "The update was not installed, because Windows did not get your permission.\n\nPress Retry and choose Yes.",
                                &["لم يُثبَّت التحديث لأن Windows لم يحصل على الإذن.", "اضغط Retry (إعادة المحاولة) ثم اختر Yes (نعم)."],
                            )
                        } else {
                            both(
                                &format!("The update could not start (Windows error {e}).\n\nPress Retry, or download the app again from the academy website."),
                                &["تعذّر بدء التحديث.", "اضغط Retry (إعادة المحاولة)، أو نزّل التطبيق مرة أخرى من موقع الأكاديمية."],
                            )
                        };
                        buttons = MB_RETRYCANCEL;
                    }
                }
            }
        }
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn quote(a: OsString) -> String {
        let a = a.to_string_lossy().into_owned();
        if a.contains(' ') { format!("\"{a}\"") } else { a }
    }
}

fn main() {
    #[cfg(windows)]
    win::main();
}
