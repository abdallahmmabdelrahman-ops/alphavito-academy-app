// Exam lockdown on Windows (and, further down, on macOS): what runs while an exam page is open.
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

// Each platform uses only its own half of this file.
#![allow(dead_code)]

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
#[allow(dead_code)]
static WATCHING: AtomicBool = AtomicBool::new(false);

pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}

// ---------- macOS ----------

/// The same block-list for macOS, as the programs are called on a Mac. Each entry is matched,
/// case-insensitively, against the program's own name and the name of the app it belongs to
/// ("zoom.us" also covers Zoom's screen-sharing helper inside zoom.us.app). An entry ending in "*"
/// matches every name that starts with it ("Camtasia*" covers "Camtasia 2024").
pub const MAC_SEB_LIST: &[&str] = &[
    // obs*.exe, Camtasia, CamRecorder, Snagit, TSCHelp
    "OBS", "obs", "Camtasia*", "Snagit*", "SnagitHelper*",
    // Loom, Debut, VLC, Zoom, Teams, Discord, TeamViewer, AnyDesk, mstsc (Remote Desktop / Windows App)
    "Loom", "Debut", "VLC", "zoom.us", "Microsoft Teams*", "MSTeams", "Discord", "TeamViewer*", "AnyDesk",
    "Microsoft Remote Desktop", "Windows App",
    // Snipping Tool / Screen Sketch: the Mac's own screenshot app and its Shift-Command-5 toolbar
    "Screenshot", "screencaptureui",
];

/// Common Mac capture, meeting and remote-control programs that the .seb list does not name.
pub const MAC_EXTRA_LIST: &[&str] = &[
    "QuickTime Player", "CleanShot X", "Kap", "Gyazo", "Lightshot Screenshot", "Monosnap", "Skitch",
    "Greenshot", "ScreenFlow", "Capto", "Screen Studio", "Movavi Screen Recorder*", "ApowerREC",
    "Ecamm Live", "Streamlabs*", "XSplit*", "Skype", "Webex", "Cisco Webex Meetings", "GoTo*", "FaceTime",
    "RustDesk", "Parsec", "Splashtop Streamer", "Supremo", "Jump Desktop Connect", "VNC Server",
    "ChromeRemoteDesktopHost", "remoting_me2me_host", "Screen Sharing", "Remote Desktop",
];

/// Web browsers, by the name of their main program. A browser can share the screen (Google Meet,
/// Zoom or Teams on the web), and on macOS 15.4 and later such a share may include the exam window,
/// so browsers are closed for the exam like the programs above. Only the main program is matched (not
/// every program inside the browser's app), so macOS's own helpers that live inside Safari are left
/// alone; closing the main program ends its tabs and any screen share.
pub const MAC_BROWSERS: &[&str] = &[
    "Safari", "Safari Technology Preview", "Google Chrome", "Google Chrome Beta", "Google Chrome Dev",
    "Google Chrome Canary", "Chromium", "Microsoft Edge", "Microsoft Edge Beta", "Microsoft Edge Dev",
    "Microsoft Edge Canary", "firefox", "Brave Browser", "Brave Browser Beta", "Brave Browser Nightly",
    "Arc", "Opera", "Opera GX", "Vivaldi", "Orion", "DuckDuckGo", "zen", "Yandex", "Comet", "Dia",
    "Sidekick", "Thorium", "Waterfox", "LibreWolf", "Tor Browser",
];

fn mac_entry_matches(entry: &str, name: &str) -> bool {
    match entry.strip_suffix('*') {
        Some(prefix) => name.len() >= prefix.len() && name[..prefix.len()].eq_ignore_ascii_case(prefix),
        None => entry.eq_ignore_ascii_case(name),
    }
}

/// The program's own name and the app it belongs to (the outermost "X.app" in its path).
pub fn mac_names(path: &str) -> (String, Option<String>) {
    let exe = path.rsplit('/').next().unwrap_or(path).to_string();
    let app = path
        .split('/')
        .find_map(|c| c.strip_suffix(".app").filter(|n| !n.is_empty()))
        .map(|n| n.to_string());
    (exe, app)
}

/// Is this Mac program on the block-list? On a Mac every match must be closed.
pub fn classify_mac(path: &str) -> Option<Tier> {
    let (exe, app) = mac_names(path);
    let hit = |n: &str| MAC_SEB_LIST.iter().chain(MAC_EXTRA_LIST.iter()).any(|e| mac_entry_matches(e, n));
    let browser = MAC_BROWSERS.iter().any(|e| e.eq_ignore_ascii_case(&exe));
    if hit(&exe) || app.as_deref().map(hit).unwrap_or(false) || browser {
        Some(Tier::Program)
    } else {
        None
    }
}

/// Mac key codes (Carbon kVK_*).
pub const MK_LEFT: i64 = 123;
pub const MK_RIGHT: i64 = 124;
pub const MK_DOWN: i64 = 125;
pub const MK_UP: i64 = 126;
const MK_C: i64 = 8;
const MK_X: i64 = 7;
const MK_3: i64 = 20;
const MK_4: i64 = 21;
const MK_5: i64 = 23;
const MK_6: i64 = 22;

pub const MF_SHIFT: u64 = 0x0002_0000;
pub const MF_CONTROL: u64 = 0x0004_0000;
pub const MF_OPTION: u64 = 0x0008_0000;
pub const MF_COMMAND: u64 = 0x0010_0000;

/// During an exam only the plain arrow keys work on a Mac. Command, Control and Option with an
/// arrow switch desktops or windows, so those are blocked too (Shift is allowed).
pub fn mac_key_allowed(code: i64, flags: u64) -> bool {
    matches!(code, MK_LEFT | MK_RIGHT | MK_DOWN | MK_UP) && flags & (MF_COMMAND | MF_CONTROL | MF_OPTION) == 0
}

/// What a blocked Mac key press means, for reporting.
pub fn mac_key_event(code: i64, flags: u64) -> Option<Event> {
    let cmd = flags & MF_COMMAND != 0;
    let shift = flags & MF_SHIFT != 0;
    match code {
        // Shift-Command-3 (whole screen), -4 (area), -5 (toolbar), -6 (Touch Bar)
        MK_3 if cmd && shift => Some(Event::PrintScreen),
        MK_4 | MK_5 | MK_6 if cmd && shift => Some(Event::Snip),
        MK_C | MK_X if cmd => Some(Event::Copy),
        _ => None,
    }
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

// ---------- macOS lockdown ----------
//
// - Capture programs and web browsers: listed with `ps` every 0.7 seconds and closed (only this person's own programs:
//   macOS does not let an app close other users' programs).
// - Keyboard: a keyboard event tap lets only the plain arrow keys through. macOS allows this only
//   after the person turns Alphavito Academy on under System Settings → Privacy & Security →
//   Accessibility; without it the exam does not start. The tap belongs to this process, so it goes
//   away when the app closes or crashes.
// - Clipboard: emptied at the start and whenever anything puts something on it.
// - Remote control: macOS Screen Sharing / Remote Management (screensharingd) refuses the exam.
#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;
    use core_foundation_sys::base::{CFRelease, CFTypeRef};
    use core_foundation_sys::dictionary::CFDictionaryRef;
    use core_foundation_sys::mach_port::{CFMachPortCreateRunLoopSource, CFMachPortInvalidate, CFMachPortRef};
    use core_foundation_sys::runloop::{
        kCFRunLoopCommonModes, CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRef, CFRunLoopRun, CFRunLoopStop,
    };
    use core_foundation_sys::string::CFStringRef;
    use std::ffi::c_void;
    use std::process::Command;
    use std::sync::atomic::AtomicPtr;
    use std::time::Duration;

    type CGEventRef = *mut c_void;
    type TapCallback = extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventTapCreate(tap: u32, place: u32, options: u32, mask: u64, callback: TapCallback, info: *mut c_void) -> CFMachPortRef;
        fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
        fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
        fn CGEventGetFlags(event: CGEventRef) -> u64;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        static kAXTrustedCheckOptionPrompt: CFStringRef;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    }

    const HID_TAP: u32 = 0; // kCGHIDEventTap: before the system's own shortcuts
    const SESSION_TAP: u32 = 1; // kCGSessionEventTap
    const HEAD_INSERT: u32 = 0;
    const TAP_DEFAULT: u32 = 0; // may change or drop events
    const KEY_DOWN: u32 = 10;
    const KEY_UP: u32 = 11;
    const TAP_DISABLED_TIMEOUT: u32 = 0xFFFF_FFFE;
    const TAP_DISABLED_INPUT: u32 = 0xFFFF_FFFF;
    const KEYCODE_FIELD: u32 = 9; // kCGKeyboardEventKeycode

    // ---------- keyboard ----------

    /// May this app watch and block keys (System Settings → Privacy & Security → Accessibility)?
    /// With `prompt`, macOS shows its own message and adds the app to that list, switched off.
    pub fn keyboard_allowed(prompt: bool) -> bool {
        unsafe {
            let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
            let opts = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::from(prompt).as_CFType())]);
            AXIsProcessTrustedWithOptions(opts.as_concrete_TypeRef())
        }
    }

    /// Opens System Settings at Privacy & Security → Accessibility.
    pub fn open_accessibility_settings() {
        let _ = Command::new("/usr/bin/open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn();
    }

    static TAP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static LOOP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    extern "C" fn tap_proc(_proxy: *mut c_void, kind: u32, event: CGEventRef, _info: *mut c_void) -> CGEventRef {
        if kind == TAP_DISABLED_TIMEOUT || kind == TAP_DISABLED_INPUT {
            // macOS switches a slow tap off; switch it straight back on.
            let tap = TAP.load(Ordering::SeqCst);
            if !tap.is_null() {
                unsafe { CGEventTapEnable(tap as CFMachPortRef, true) };
            }
            return event;
        }
        if kind != KEY_DOWN && kind != KEY_UP {
            return event;
        }
        let (code, flags) = unsafe { (CGEventGetIntegerValueField(event, KEYCODE_FIELD), CGEventGetFlags(event)) };
        if mac_key_allowed(code, flags) {
            return event;
        }
        if kind == KEY_DOWN {
            if let Some(e) = mac_key_event(code, flags) {
                emit(e);
            }
        }
        std::ptr::null_mut() // swallow the key
    }

    /// Starts the keyboard block. False when macOS refused it (Accessibility not allowed).
    fn tap_on() -> bool {
        if !TAP.load(Ordering::SeqCst).is_null() {
            return true;
        }
        let (tx, rx) = channel::<bool>();
        std::thread::spawn(move || unsafe {
            let mask = (1u64 << KEY_DOWN) | (1u64 << KEY_UP);
            let mut tap = CGEventTapCreate(HID_TAP, HEAD_INSERT, TAP_DEFAULT, mask, tap_proc, std::ptr::null_mut());
            if tap.is_null() {
                tap = CGEventTapCreate(SESSION_TAP, HEAD_INSERT, TAP_DEFAULT, mask, tap_proc, std::ptr::null_mut());
            }
            if tap.is_null() {
                let _ = tx.send(false);
                return;
            }
            let src = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            let rl: CFRunLoopRef = CFRunLoopGetCurrent();
            CFRunLoopAddSource(rl, src, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
            TAP.store(tap as *mut c_void, Ordering::SeqCst);
            LOOP.store(rl as *mut c_void, Ordering::SeqCst);
            let _ = tx.send(true);
            CFRunLoopRun(); // until tap_off stops it
            CGEventTapEnable(tap, false);
            CFMachPortInvalidate(tap);
            CFRelease(src as CFTypeRef);
            CFRelease(tap as CFTypeRef);
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false)
    }

    fn tap_off() {
        TAP.store(std::ptr::null_mut(), Ordering::SeqCst);
        let rl = LOOP.swap(std::ptr::null_mut(), Ordering::SeqCst);
        if !rl.is_null() {
            unsafe { CFRunLoopStop(rl as CFRunLoopRef) };
        }
    }

    pub fn keyboard_blocked() -> bool {
        !TAP.load(Ordering::SeqCst).is_null()
    }

    // ---------- clipboard ----------

    fn pasteboard<T>(f: impl FnOnce(*mut objc2::runtime::AnyObject) -> T) -> Option<T> {
        use objc2::runtime::AnyObject;
        use objc2::{class, msg_send};
        objc2::rc::autoreleasepool(|_| unsafe {
            let pb: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
            if pb.is_null() { None } else { Some(f(pb)) }
        })
    }

    pub fn clear_clipboard() {
        let _ = pasteboard(|pb| unsafe {
            let _: isize = objc2::msg_send![pb, clearContents];
        });
    }

    fn clipboard_count() -> isize {
        pasteboard(|pb| unsafe { objc2::msg_send![pb, changeCount] }).unwrap_or(0)
    }

    // ---------- programs ----------

    #[derive(Clone, Debug)]
    pub struct Found {
        pub pid: u32,
        pub name: String,
        pub tier: Tier,
    }

    /// Every running program: process id, owner and full path.
    fn processes() -> Vec<(u32, u32, String)> {
        let out = match Command::new("/bin/ps").args(["-axww", "-o", "pid=,uid=,comm="]).output() {
            Ok(o) => o,
            Err(_) => return Vec::new(),
        };
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| {
                let l = l.trim_start();
                let (pid, rest) = l.split_once(char::is_whitespace)?;
                let rest = rest.trim_start();
                let (uid, path) = rest.split_once(char::is_whitespace)?;
                Some((pid.parse().ok()?, uid.parse().ok()?, path.trim().to_string()))
            })
            .collect()
    }

    /// Block-listed programs this person is running.
    pub fn running_programs() -> Vec<Found> {
        let me = unsafe { libc::getuid() };
        let mine = std::process::id();
        processes()
            .into_iter()
            .filter(|(pid, uid, _)| *uid == me && *pid != mine)
            .filter_map(|(pid, _, path)| {
                let tier = classify_mac(&path)?;
                let (exe, app) = mac_names(&path);
                Some(Found { pid, name: app.unwrap_or(exe), tier })
            })
            .collect()
    }

    fn kill(pid: u32) -> bool {
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) == 0 }
    }

    /// Closes the programs. Returns the names of those macOS would not close.
    pub fn close(found: &[Found]) -> Vec<String> {
        let mut stuck = Vec::new();
        for f in found {
            if !kill(f.pid) && !stuck.contains(&f.name) {
                stuck.push(f.name.clone());
            }
        }
        if !stuck.is_empty() {
            std::thread::sleep(Duration::from_millis(400));
            let now = running_programs();
            stuck.retain(|n| now.iter().any(|f| &f.name == n));
        }
        stuck
    }

    /// True while someone is connected to this Mac with Screen Sharing or Remote Management
    /// (macOS starts screensharingd only for a connection).
    pub fn remote_session() -> bool {
        processes().iter().any(|(_, _, p)| mac_names(p).0 == "screensharingd")
    }

    /// The Mac's virtual-machine model, if this macOS runs in one.
    pub fn virtual_machine() -> Option<String> {
        let read = |k: &str| {
            Command::new("/usr/sbin/sysctl")
                .args(["-n", k])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default()
        };
        let model = read("hw.model");
        let lower = model.to_lowercase();
        let signs = ["virtualmac", "vmware", "parallels", "virtualbox", "qemu"];
        if read("kern.hv_vmm_present") == "1" || signs.iter().any(|s| lower.contains(s)) {
            Some(if model.is_empty() { "virtual machine".into() } else { model })
        } else {
            None
        }
    }

    // ---------- start / stop ----------

    /// The exam page opened: block the keyboard (when macOS allows it) and empty the clipboard.
    pub fn begin() {
        GENERATION.fetch_add(1, Ordering::SeqCst);
        if keyboard_allowed(false) {
            tap_on();
        }
        clear_clipboard();
    }

    /// Starts the keyboard block after the person allowed it during the exam-start checks.
    pub fn keyboard_on() -> bool {
        tap_on()
    }

    /// The start checks passed: watch for capture programs, remote control and the clipboard.
    pub fn watch() {
        let gen = generation();
        if WATCHING.swap(true, Ordering::SeqCst) {
            return;
        }
        std::thread::spawn(move || {
            let mut reported: HashSet<String> = HashSet::new();
            let mut stuck_sent: HashSet<String> = HashSet::new();
            let mut clip = clipboard_count();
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
                    for f in found.iter().filter(|f| !stuck.contains(&f.name)) {
                        if reported.insert(f.name.to_lowercase()) {
                            emit(Event::Closed(f.name.clone()));
                        }
                    }
                }
                let c = clipboard_count();
                if c != clip {
                    clear_clipboard();
                    clip = clipboard_count();
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            WATCHING.store(false, Ordering::SeqCst);
        });
    }

    /// The exam page closed: give the keyboard back and stop watching.
    pub fn end() {
        GENERATION.fetch_add(1, Ordering::SeqCst);
        tap_off();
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

    #[test]
    fn mac_programs_match_by_program_or_app_name() {
        let t = |p: &str| classify_mac(p);
        assert_eq!(t("/Applications/OBS.app/Contents/MacOS/OBS"), Some(Tier::Program));
        assert_eq!(t("/Applications/zoom.us.app/Contents/Frameworks/cpthost.app/Contents/MacOS/CptHost"), Some(Tier::Program));
        assert_eq!(t("/Applications/Camtasia 2024.app/Contents/MacOS/Camtasia 2024"), Some(Tier::Program));
        assert_eq!(t("/Applications/Microsoft Teams.app/Contents/MacOS/MSTeams"), Some(Tier::Program));
        assert_eq!(t("/System/Library/CoreServices/screencaptureui.app/Contents/MacOS/screencaptureui"), Some(Tier::Program));
        assert_eq!(t("/System/Applications/QuickTime Player.app/Contents/MacOS/QuickTime Player"), Some(Tier::Program));
        assert_eq!(t("/Applications/Safari.app/Contents/MacOS/Safari"), Some(Tier::Program));
        assert_eq!(t("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"), Some(Tier::Program));
        assert_eq!(t("/Applications/Firefox.app/Contents/MacOS/firefox"), Some(Tier::Program));
        assert_eq!(t("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"), Some(Tier::Program));
        assert_eq!(t("/Applications/Arc.app/Contents/MacOS/Arc"), Some(Tier::Program));
        // Only a browser's main program: its helpers and macOS's own Safari services are left alone.
        assert_eq!(t("/Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Framework.framework/Versions/1/Helpers/Google Chrome Helper.app/Contents/MacOS/Google Chrome Helper"), None);
        assert_eq!(t("/Applications/Safari.app/Contents/XPCServices/com.apple.Safari.SafeBrowsing.Service.xpc/Contents/MacOS/com.apple.Safari.SafeBrowsing.Service"), None);
        assert_eq!(t("/System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent"), None);
        assert_eq!(t("/usr/libexec/obsd"), None);
        assert_eq!(t("/Applications/Alphavito Academy.app/Contents/MacOS/alphavito-academy"), None);
        assert_eq!(mac_names("/Applications/zoom.us.app/Contents/MacOS/zoom.us"), ("zoom.us".to_string(), Some("zoom.us".to_string())));
    }

    #[test]
    fn mac_only_plain_arrows_pass() {
        for k in [MK_LEFT, MK_RIGHT, MK_UP, MK_DOWN] {
            assert!(mac_key_allowed(k, 0));
            assert!(mac_key_allowed(k, MF_SHIFT | 0x0080_0000 | 0x0020_0000)); // arrows carry Fn and keypad flags
            assert!(!mac_key_allowed(k, MF_CONTROL)); // Control-arrow switches desktops
            assert!(!mac_key_allowed(k, MF_COMMAND));
            assert!(!mac_key_allowed(k, MF_OPTION));
        }
        // Tab, Q, C, V, Escape, Return, Space, 3
        for k in [48, 12, 8, 9, 53, 36, 49, 20] {
            assert!(!mac_key_allowed(k, 0), "{k}");
        }
    }

    #[test]
    fn mac_reports_the_capture_shortcuts() {
        let cs = MF_COMMAND | MF_SHIFT;
        assert_eq!(mac_key_event(20, cs), Some(Event::PrintScreen));
        assert_eq!(mac_key_event(21, cs), Some(Event::Snip));
        assert_eq!(mac_key_event(23, cs), Some(Event::Snip));
        assert_eq!(mac_key_event(20, MF_SHIFT), None);
        assert_eq!(mac_key_event(8, MF_COMMAND), Some(Event::Copy));
        assert_eq!(mac_key_event(7, MF_COMMAND), Some(Event::Copy));
        assert_eq!(mac_key_event(8, 0), None);
    }
}
