// Exam lockdown on Windows: what runs while an exam page is open.
//
// - Capture programs: the screen recorders, snipping tools, meeting and remote-control programs from
//   the academy's Safe Exam Browser (.seb) block-list, plus a few common ones it does not name, are
//   closed when the exam starts (after the person agrees) and closed again if they are started
//   during the exam. A program that cannot be closed ends the exam session in the app.
// - Keyboard: only the four arrow keys work. Every other key (Print Screen, Win, Alt+Tab, Ctrl+C/X/V,
//   Win+Shift+S, Escape, letters…) is swallowed by a low-level keyboard hook. The mouse is untouched.
// - Clipboard: emptied when the exam starts and whenever anything puts something on it.
// - Remote desktop: an exam cannot run in a remote session.
//
// Everything stops when the exam page closes. The keyboard hook belongs to this process, so if the
// app is closed or crashes Windows removes it at once and the keyboard works again.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

/// Programs from the .seb block-list (Applications → Prohibited processes), exactly as the
/// academy's Safe Exam Browser set-up lists them.
pub const SEB_LIST: &[&str] = &[
    "obs64.exe", "obs32.exe", "obs.exe", "CamtasiaStudio.exe", "Camtasia.exe", "CamRecorder.exe",
    "Snagit32.exe", "SnagitEditor.exe", "SnagitCapture.exe", "TSCHelp.exe", "ShareX.exe", "bdcam.exe",
    "bandicam.exe", "Loom.exe", "ScreenToGif.exe", "GameBar.exe", "GameBarPresenceWriter.exe",
    "SnippingTool.exe", "ScreenSketch.exe", "NVIDIA Share.exe", "nvsphelper64.exe", "nvcontainer.exe",
    "RadeonSoftware.exe", "amdow.exe", "AMDRSServ.exe", "Fraps.exe", "Action.exe", "Dxtory.exe",
    "Debut.exe", "vlc.exe", "Zoom.exe", "Teams.exe", "ms-teams.exe", "Discord.exe", "TeamViewer.exe",
    "AnyDesk.exe", "mstsc.exe",
];

/// Common capture, streaming and remote-control programs that the .seb list does not name.
pub const EXTRA_LIST: &[&str] = &[
    "ScreenClippingHost.exe", "Lightshot.exe", "Greenshot.exe", "Gyazo.exe", "PicPick.exe",
    "Screenpresso.exe", "ScreenRec.exe", "ApowerREC.exe", "FBRecorder.exe", "XSplit.Core.exe",
    "Streamlabs OBS.exe", "Streamlabs Desktop.exe", "Medal.exe", "Skype.exe", "CiscoCollabHost.exe",
    "atmgr.exe", "g2mcomm.exe", "rustdesk.exe", "parsecd.exe", "winvnc.exe", "tvnserver.exe",
    "vncserver.exe", "remoting_desktop.exe", "SRServer.exe", "Supremo.exe", "UltraViewer_Desktop.exe",
    "AA_v3.exe", "quickassist.exe", "msra.exe",
];

/// Graphics-driver and Game Bar helpers that are on the list but run on most computers. They are
/// closed quietly when possible; if Windows refuses, the exam goes on (the exam window is hidden
/// from capture in any case) and nothing is reported.
pub const HELPERS: &[&str] = &[
    "nvcontainer.exe", "nvsphelper64.exe", "amdow.exe", "AMDRSServ.exe", "GameBarPresenceWriter.exe",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Must be closed for the exam to run.
    Program,
    /// Closed when possible, never blocks the exam.
    Helper,
}

/// Is this executable on the block-list? Case-insensitive, by file name, as Safe Exam Browser does.
pub fn classify(exe: &str) -> Option<Tier> {
    let eq = |s: &&str| s.eq_ignore_ascii_case(exe);
    if HELPERS.iter().any(eq) {
        Some(Tier::Helper)
    } else if SEB_LIST.iter().any(eq) || EXTRA_LIST.iter().any(eq) {
        Some(Tier::Program)
    } else {
        None
    }
}

pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;

/// During an exam only the arrow keys reach any program.
pub fn key_allowed(vk: u32) -> bool {
    matches!(vk, VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN)
}

/// What the lockdown tells the app (the app reports it to the academy).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Print Screen was pressed (and blocked).
    PrintScreen,
    /// Win + Shift + S was pressed (and blocked).
    Snip,
    /// Ctrl + C or Ctrl + X was pressed (and blocked).
    Copy,
    /// A capture program was started during the exam and has been closed.
    Closed(String),
    /// A capture program is running and Windows would not let the app close it.
    CannotClose(String),
    /// The exam is being shown over remote desktop.
    Remote,
}

static EVENTS: OnceLock<Mutex<Sender<Event>>> = OnceLock::new();

/// Call once; the app reads the events from the returned receiver.
pub fn events() -> Receiver<Event> {
    let (tx, rx) = channel();
    let _ = EVENTS.set(Mutex::new(tx));
    rx
}

fn emit(e: Event) {
    if let Some(m) = EVENTS.get() {
        if let Ok(tx) = m.lock() {
            let _ = tx.send(e);
        }
    }
}

/// Keyboard state seen by the hook. The hook swallows keys, so Windows' own key state does not
/// change for them and is no use here.
#[derive(Default)]
struct Mods {
    ctrl: bool,
    shift: bool,
    win: bool,
}

/// Decides what a blocked key press means, for reporting. Pure, so it can be tested anywhere.
fn key_event(m: &mut Mods, vk: u32, down: bool) -> Option<Event> {
    match vk {
        0x11 | 0xA2 | 0xA3 => m.ctrl = down,  // Ctrl, left, right
        0x10 | 0xA0 | 0xA1 => m.shift = down, // Shift, left, right
        0x5B | 0x5C => m.win = down,          // Win, left, right
        _ => {}
    }
    if !down {
        return None;
    }
    match vk {
        0x2C => Some(Event::PrintScreen),
        0x53 if m.win && m.shift => Some(Event::Snip),
        0x43 | 0x58 if m.ctrl => Some(Event::Copy),
        _ => None,
    }
}

/// Changes each time an exam starts or ends, so work started for one exam stops for the next.
static GENERATION: AtomicU64 = AtomicU64::new(0);
static WATCHING: AtomicBool = AtomicBool::new(false);

pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

#[cfg(windows)]
pub use sys::*;

#[cfg(windows)]
mod sys {
    use super::*;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcessId, GetCurrentThreadId, OpenProcess, TerminateProcess, PROCESS_TERMINATE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, GetSystemMetrics, MessageBoxW, PostThreadMessageW, SetWindowsHookExW,
        UnhookWindowsHookEx, HC_ACTION, IDOK, KBDLLHOOKSTRUCT, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_OKCANCEL,
        MB_SETFOREGROUND, MB_TOPMOST, MSG, SM_REMOTESESSION, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    // ---------- keyboard ----------

    static HOOK_THREAD: Mutex<Option<u32>> = Mutex::new(None);
    static MODS: Mutex<Mods> = Mutex::new(Mods { ctrl: false, shift: false, win: false });

    unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 && lparam != 0 {
            let k = &*(lparam as *const KBDLLHOOKSTRUCT);
            if !key_allowed(k.vkCode) {
                let down = wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN;
                // try_lock: the hook must answer quickly and never wait.
                if let Ok(mut m) = MODS.try_lock() {
                    if let Some(e) = key_event(&mut m, k.vkCode, down) {
                        emit(e);
                    }
                }
                return 1; // swallow the key
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    fn hook_on() {
        let mut slot = HOOK_THREAD.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return;
        }
        let (tx, rx) = channel::<u32>();
        std::thread::spawn(move || unsafe {
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), GetModuleHandleW(std::ptr::null()), 0);
            let _ = tx.send(GetCurrentThreadId());
            if hook.is_null() {
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            // The hook runs on this thread's message loop; WM_QUIT ends it.
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            UnhookWindowsHookEx(hook);
        });
        if let Ok(tid) = rx.recv_timeout(Duration::from_secs(5)) {
            *slot = Some(tid);
        }
        if let Ok(mut m) = MODS.lock() {
            *m = Mods::default();
        }
    }

    fn hook_off() {
        let mut slot = HOOK_THREAD.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tid) = slot.take() {
            unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) };
        }
    }

    // ---------- clipboard ----------

    pub fn clear_clipboard() {
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }

    // ---------- programs ----------

    #[derive(Clone, Debug)]
    pub struct Found {
        pub pid: u32,
        pub name: String,
        pub tier: Tier,
    }

    fn session_of(pid: u32) -> Option<u32> {
        let mut s = 0u32;
        if unsafe { ProcessIdToSessionId(pid, &mut s) } != 0 { Some(s) } else { None }
    }

    /// Block-listed programs running in this person's Windows session. Services in other sessions
    /// cannot see this desktop and are left alone.
    pub fn running_programs() -> Vec<Found> {
        let mine = session_of(unsafe { GetCurrentProcessId() });
        let mut out = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return out;
            }
            let mut e: PROCESSENTRY32W = std::mem::zeroed();
            e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e) != 0;
            while ok {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                let name = String::from_utf16_lossy(&e.szExeFile[..len]);
                if let Some(tier) = classify(&name) {
                    if mine.is_none() || session_of(e.th32ProcessID) == mine {
                        out.push(Found { pid: e.th32ProcessID, name, tier });
                    }
                }
                ok = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        out
    }

    fn kill(pid: u32) -> bool {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if h.is_null() {
                return false;
            }
            let ok = TerminateProcess(h, 1) != 0;
            CloseHandle(h);
            ok
        }
    }

    /// Closes the programs. Returns the names of the must-close programs Windows would not close
    /// (helpers never count).
    pub fn close(found: &[Found]) -> Vec<String> {
        let mut stuck = Vec::new();
        for f in found {
            if !kill(f.pid) && f.tier == Tier::Program && !stuck.contains(&f.name) {
                stuck.push(f.name.clone());
            }
        }
        if !stuck.is_empty() {
            // A program that was closing anyway is not stuck.
            std::thread::sleep(Duration::from_millis(400));
            let now = running_programs();
            stuck.retain(|n| now.iter().any(|f| &f.name == n));
        }
        stuck
    }

    /// True when this Windows session is shown over remote desktop.
    pub fn remote_session() -> bool {
        unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
    }

    // ---------- start / stop ----------

    /// The exam page opened: block the keyboard and empty the clipboard at once.
    pub fn begin() {
        GENERATION.fetch_add(1, Ordering::SeqCst);
        hook_on();
        clear_clipboard();
    }

    /// The start checks passed: watch for capture programs and the clipboard until the exam ends.
    pub fn watch() {
        let gen = generation();
        if WATCHING.swap(true, Ordering::SeqCst) {
            return; // the previous watcher sees the new generation and carries on for it
        }
        std::thread::spawn(move || {
            let mut reported: HashSet<String> = HashSet::new();
            let mut stuck_sent: HashSet<String> = HashSet::new();
            let mut clip = unsafe { GetClipboardSequenceNumber() };
            let mut remote_sent = false;
            let mut gen = gen;
            loop {
                if !super::active() {
                    break;
                }
                let g = generation();
                if g != gen {
                    gen = g;
                    reported.clear();
                    stuck_sent.clear();
                    remote_sent = false;
                }
                if remote_session() && !remote_sent {
                    remote_sent = true;
                    emit(Event::Remote);
                }
                let found = running_programs();
                if !found.is_empty() {
                    let stuck = close(&found);
                    for name in &stuck {
                        if stuck_sent.insert(name.clone()) {
                            emit(Event::CannotClose(name.clone()));
                        }
                    }
                    for f in found.iter().filter(|f| f.tier == Tier::Program && !stuck.contains(&f.name)) {
                        if reported.insert(f.name.to_lowercase()) {
                            emit(Event::Closed(f.name.clone()));
                        }
                    }
                }
                let c = unsafe { GetClipboardSequenceNumber() };
                if c != clip {
                    clear_clipboard();
                    clip = unsafe { GetClipboardSequenceNumber() };
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            WATCHING.store(false, Ordering::SeqCst);
        });
    }

    /// The exam page closed: give the keyboard back and stop watching.
    pub fn end() {
        GENERATION.fetch_add(1, Ordering::SeqCst);
        hook_off();
    }

    // ---------- messages ----------

    /// OK / Cancel question in front of the exam window. True for OK.
    pub fn ask(owner: isize, title: &str, text: &str) -> bool {
        let (t, c) = (wide(text), wide(title));
        unsafe {
            MessageBoxW(owner as HWND, t.as_ptr(), c.as_ptr(), MB_OKCANCEL | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) == IDOK
        }
    }

    pub fn tell(owner: isize, title: &str, text: &str) {
        let (t, c) = (wide(text), wide(title));
        unsafe {
            MessageBoxW(owner as HWND, t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND);
        }
    }
}

/// Set by the app: is an exam page open right now?
static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_active(on: bool) {
    ACTIVE.store(on, Ordering::SeqCst);
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_match_case_insensitively() {
        assert_eq!(classify("OBS64.EXE"), Some(Tier::Program));
        assert_eq!(classify("snippingtool.exe"), Some(Tier::Program));
        assert_eq!(classify("NVIDIA Share.exe"), Some(Tier::Program));
        assert_eq!(classify("nvcontainer.exe"), Some(Tier::Helper));
        assert_eq!(classify("explorer.exe"), None);
        assert_eq!(classify("obs64"), None);
    }

    #[test]
    fn every_seb_program_is_covered_and_helpers_are_on_the_seb_list() {
        assert_eq!(SEB_LIST.len(), 37);
        for p in SEB_LIST {
            assert!(classify(p).is_some(), "{p}");
        }
        for h in HELPERS {
            assert!(SEB_LIST.iter().any(|s| s.eq_ignore_ascii_case(h)), "{h}");
        }
    }

    #[test]
    fn only_arrows_pass() {
        for vk in [VK_LEFT, VK_UP, VK_RIGHT, VK_DOWN] {
            assert!(key_allowed(vk));
        }
        // Print Screen, Win, Tab, Alt, Ctrl, C, X, V, Esc, Enter, Space, F12, Delete
        for vk in [0x2C, 0x5B, 0x09, 0x12, 0x11, 0x43, 0x58, 0x56, 0x1B, 0x0D, 0x20, 0x7B, 0x2E] {
            assert!(!key_allowed(vk), "{vk:#x}");
        }
    }

    #[test]
    fn reports_the_capture_shortcuts() {
        let mut m = Mods::default();
        assert_eq!(key_event(&mut m, 0x2C, true), Some(Event::PrintScreen));
        // Win + Shift + S
        assert_eq!(key_event(&mut m, 0x5B, true), None);
        assert_eq!(key_event(&mut m, 0xA0, true), None);
        assert_eq!(key_event(&mut m, 0x53, true), Some(Event::Snip));
        key_event(&mut m, 0xA0, false);
        key_event(&mut m, 0x5B, false);
        assert_eq!(key_event(&mut m, 0x53, true), None);
        // Ctrl + C, Ctrl + X
        key_event(&mut m, 0xA2, true);
        assert_eq!(key_event(&mut m, 0x43, true), Some(Event::Copy));
        assert_eq!(key_event(&mut m, 0x58, true), Some(Event::Copy));
        assert_eq!(key_event(&mut m, 0x43, false), None);
        key_event(&mut m, 0xA2, false);
        assert_eq!(key_event(&mut m, 0x43, true), None);
    }
}
