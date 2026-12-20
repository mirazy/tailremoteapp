use super::{
    set_capture_enabled, HookEvent, CAPTURE_ENABLED, SESSION_HWND, SWAP_CTRL_WIN, WINDOW_FOCUSED,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_F4, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RIDEV_NOHOTKEYS, RIDEV_REMOVE, RID_INPUT, RIM_TYPEKEYBOARD,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, DispatchMessageW, GetAncestor, GetForegroundWindow,
    GetMessageW, IsChild, PeekMessageW, PostThreadMessageW, SetWindowLongPtrW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, GA_ROOT, GA_ROOTOWNER, GWLP_WNDPROC, KBDLLHOOKSTRUCT,
    MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_INPUT, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WNDPROC,
};

static HOOK_TX: OnceLock<Sender<HookEvent>> = OnceLock::new();
static ORIG_WNDPROCS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();
static HELPER_STDIN: OnceLock<Mutex<Option<ChildStdin>>> = OnceLock::new();
static RAW_INPUT_ACTIVE: AtomicBool = AtomicBool::new(false);
static WIN_LEFT_HELD: AtomicBool = AtomicBool::new(false);
static WIN_RIGHT_HELD: AtomicBool = AtomicBool::new(false);
static LAST_RCTRL_UP_MS: AtomicU64 = AtomicU64::new(0);
static RCTRL_IS_DOWN: AtomicBool = AtomicBool::new(false);

// Helper-only swallowed key trackers so keyup is always delivered even if Alt/Ctrl releases first.
static SWALLOWED_TAB: AtomicBool = AtomicBool::new(false);
static SWALLOWED_F4: AtomicBool = AtomicBool::new(false);
static SWALLOWED_SPACE: AtomicBool = AtomicBool::new(false);
static SWALLOWED_ESC: AtomicBool = AtomicBool::new(false);

const CREATE_NO_WINDOW: u32 = 0x08000000;
const DOUBLE_TAP_MS: u64 = 350;
const RI_KEY_BREAK_FLAG: u16 = 0x0001;
const LLKHF_ALTDOWN_FLAG: u32 = 0x00000020;

#[derive(Serialize, Deserialize)]
struct HelperState {
    capture: bool,
    swap: bool,
    hwnd: isize,
    focused: bool,
}

fn orig_wndprocs() -> &'static Mutex<HashMap<isize, isize>> {
    ORIG_WNDPROCS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn helper_stdin_slot() -> &'static Mutex<Option<ChildStdin>> {
    HELPER_STDIN.get_or_init(|| Mutex::new(None))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_vk_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

pub fn sync_helper_state() {
    let state = HelperState {
        capture: CAPTURE_ENABLED.load(Ordering::Relaxed),
        swap: SWAP_CTRL_WIN.load(Ordering::Relaxed),
        hwnd: SESSION_HWND.load(Ordering::Relaxed),
        focused: WINDOW_FOCUSED.load(Ordering::Relaxed),
    };
    let Ok(line) = serde_json::to_string(&state) else {
        return;
    };
    if let Ok(mut guard) = helper_stdin_slot().lock() {
        if let Some(stdin) = guard.as_mut() {
            if writeln!(stdin, "{line}").is_err() || stdin.flush().is_err() {
                *guard = None;
            }
        }
    }
}

pub fn attach_session_raw_input(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, session_wndproc as *const () as isize);
        if prev != 0 && prev != session_wndproc as *const () as isize {
            if let Ok(mut map) = orig_wndprocs().lock() {
                map.insert(hwnd_raw, prev);
            }
        }
        register_raw_keyboard(hwnd, CAPTURE_ENABLED.load(Ordering::Relaxed));
    }
}

pub fn activate_session_raw_input(hwnd_raw: isize, capture_enabled: bool) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        register_raw_keyboard(hwnd, capture_enabled);
    }
}

pub fn detach_session_raw_input(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    unsafe {
        if SESSION_HWND.load(Ordering::Relaxed) == hwnd_raw {
            register_raw_keyboard(hwnd, false);
        }
        let prev = orig_wndprocs()
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&hwnd_raw))
            .unwrap_or(0);
        if prev != 0 {
            let _ = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, prev);
        }
    }
}

unsafe fn register_raw_keyboard(hwnd: HWND, enable: bool) {
    let rid = RAWINPUTDEVICE {
        usUsagePage: 0x01,
        usUsage: 0x06,
        dwFlags: if enable { RIDEV_NOHOTKEYS } else { RIDEV_REMOVE },
        hwndTarget: if enable { hwnd } else { HWND::default() },
    };
    if RegisterRawInputDevices(&[rid], size_of::<RAWINPUTDEVICE>() as u32).is_ok() {
        RAW_INPUT_ACTIVE.store(enable, Ordering::SeqCst);
    }
}

unsafe extern "system" fn session_wndproc(
    hwnd: HWND,
    msg: u32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if msg == WM_INPUT {
        handle_raw_input(hwnd, l_param);
    }

    let orig = orig_wndprocs()
        .lock()
        .ok()
        .and_then(|map| map.get(&(hwnd.0 as isize)).copied())
        .unwrap_or(0);
    if orig != 0 {
        let proc_fn: WNDPROC = Some(std::mem::transmute::<
            isize,
            unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        >(orig));
        return CallWindowProcW(proc_fn, hwnd, msg, w_param, l_param);
    }
    LRESULT(0)
}

unsafe fn handle_raw_input(hwnd: HWND, l_param: LPARAM) {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let res = GetRawInputData(
        HRAWINPUT(l_param.0 as *mut core::ffi::c_void),
        RID_INPUT,
        Some(&mut raw as *mut RAWINPUT as *mut core::ffi::c_void),
        &mut size,
        size_of::<RAWINPUTHEADER>() as u32,
    );
    if res == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
        return;
    }

    let kb = raw.data.keyboard;
    let vk = kb.VKey;
    let is_up = (kb.Flags as u16 & RI_KEY_BREAK_FLAG) != 0;
    let is_down = !is_up;

    // Escape hatch: Double-tap Right Ctrl toggles Capture Mode ON/OFF.
    if vk == VK_RCONTROL.0 || (vk == VK_CONTROL.0 && (kb.Flags as u16 & 0x0002) != 0) {
        if is_down {
            RCTRL_IS_DOWN.store(true, Ordering::Relaxed);
        } else if is_up && RCTRL_IS_DOWN.swap(false, Ordering::Relaxed) {
            let now = now_ms();
            let prev = LAST_RCTRL_UP_MS.swap(now, Ordering::Relaxed);
            if now.saturating_sub(prev) <= DOUBLE_TAP_MS {
                let next = !CAPTURE_ENABLED.load(Ordering::SeqCst);
                set_capture_enabled(next);
                WIN_LEFT_HELD.store(false, Ordering::Relaxed);
                WIN_RIGHT_HELD.store(false, Ordering::Relaxed);
                register_raw_keyboard(hwnd, next);
                if let Some(tx) = HOOK_TX.get() {
                    let _ = tx.send(HookEvent::ReleaseAll);
                    let _ = tx.send(HookEvent::CaptureChanged { enabled: next });
                }
                return;
            }
        }
    }

    if !CAPTURE_ENABLED.load(Ordering::Relaxed) {
        WIN_LEFT_HELD.store(false, Ordering::Relaxed);
        WIN_RIGHT_HELD.store(false, Ordering::Relaxed);
        return;
    }

    let is_win_key = vk == VK_LWIN.0 || vk == VK_RWIN.0;
    if vk == VK_LWIN.0 {
        WIN_LEFT_HELD.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RWIN.0 {
        WIN_RIGHT_HELD.store(is_down, Ordering::Relaxed);
    }

    let swap_ctrl_win = SWAP_CTRL_WIN.load(Ordering::Relaxed);
    if is_win_key {
        let alt_down = is_vk_down(VK_MENU.0) || is_vk_down(VK_LMENU.0) || is_vk_down(VK_RMENU.0);
        let ctrl_down =
            is_vk_down(VK_CONTROL.0) || is_vk_down(VK_LCONTROL.0) || is_vk_down(VK_RCONTROL.0);
        let shift_down =
            is_vk_down(VK_SHIFT.0) || is_vk_down(VK_LSHIFT.0) || is_vk_down(VK_RSHIFT.0);
        let win_held =
            WIN_LEFT_HELD.load(Ordering::Relaxed) || WIN_RIGHT_HELD.load(Ordering::Relaxed);

        let (code, key) = map_vk_to_w3c(vk, swap_ctrl_win);
        if !code.is_empty() {
            let (out_ctrl, out_meta) = if swap_ctrl_win {
                (win_held, ctrl_down)
            } else {
                (ctrl_down, win_held)
            };
            if let Some(tx) = HOOK_TX.get() {
                let _ = tx.send(HookEvent::Key {
                    action: if is_down { "keydown" } else { "keyup" }.into(),
                    code: code.to_string(),
                    key: key.to_string(),
                    ctrl: out_ctrl,
                    alt: alt_down,
                    shift: shift_down,
                    meta: out_meta,
                });
            }
        }
    }
}

/// Parent process entry: spawns our own executable with `--keyhook-helper` so that
/// `WH_KEYBOARD_LL` runs in a separate process that never registers Raw Input.
/// Windows suppresses in-process `WH_KEYBOARD_LL` hooks when the same process registers
/// Raw Input (`RIDEV_NOHOTKEYS`), which would otherwise let `Alt+Tab` slip to the local OS.
pub fn start(tx: Sender<HookEvent>) {
    let _ = HOOK_TX.set(tx.clone());

    let Ok(exe) = std::env::current_exe() else {
        return;
    };

    let Ok(mut child) = Command::new(exe)
        .arg("--keyhook-helper")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    else {
        return;
    };

    if let Some(stdin) = child.stdin.take() {
        if let Ok(mut guard) = helper_stdin_slot().lock() {
            *guard = Some(stdin);
        }
        sync_helper_state();
    }

    if let Some(stdout) = child.stdout.take() {
        std::thread::Builder::new()
            .name("win32-keyhook-reader".into())
            .spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(evt) = serde_json::from_str::<HookEvent>(&line) {
                        let _ = tx.send(evt);
                    }
                }
                let _ = child.wait();
            })
            .expect("failed to spawn keyhook helper reader thread");
    }
}

/// Out-of-process helper (`--keyhook-helper`): installs `WH_KEYBOARD_LL` with zero Raw Input
/// registration and intercepts `Alt+Tab`, `Alt+F4`, `Alt+Space`, `Alt+Esc`, `Ctrl+Esc`.
pub fn run_keyhook_helper() {
    let main_tid = unsafe { GetCurrentThreadId() };

    std::thread::Builder::new()
        .name("helper-stdin-reader".into())
        .spawn(move || {
            let stdin = std::io::stdin();
            let reader = BufReader::new(stdin.lock());
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(st) = serde_json::from_str::<HelperState>(&line) {
                    CAPTURE_ENABLED.store(st.capture, Ordering::SeqCst);
                    SWAP_CTRL_WIN.store(st.swap, Ordering::SeqCst);
                    SESSION_HWND.store(st.hwnd, Ordering::SeqCst);
                    WINDOW_FOCUSED.store(st.focused, Ordering::SeqCst);
                }
            }
            unsafe {
                let _ = PostThreadMessageW(main_tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        })
        .expect("failed to spawn helper stdin reader");

    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);

        let hmod: HINSTANCE = GetModuleHandleW(None)
            .map(HINSTANCE::from)
            .unwrap_or_default();
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), hmod, 0)
        else {
            return;
        };

        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnhookWindowsHookEx(hook);
    }
}

fn check_session_foreground() -> bool {
    let target = SESSION_HWND.load(Ordering::Relaxed);
    if target == 0 {
        return false;
    }
    unsafe {
        let fg = GetForegroundWindow();
        let fg_val = fg.0 as isize;
        if fg.0.is_null() {
            return false;
        }
        fg_val == target
            || GetAncestor(fg, GA_ROOT).0 as isize == target
            || GetAncestor(fg, GA_ROOTOWNER).0 as isize == target
            || IsChild(HWND(target as *mut core::ffi::c_void), fg).as_bool()
    }
}

fn swallowed_slot(vk: u16) -> Option<&'static AtomicBool> {
    if vk == VK_TAB.0 {
        Some(&SWALLOWED_TAB)
    } else if vk == VK_F4.0 {
        Some(&SWALLOWED_F4)
    } else if vk == VK_SPACE.0 {
        Some(&SWALLOWED_SPACE)
    } else if vk == VK_ESCAPE.0 {
        Some(&SWALLOWED_ESC)
    } else {
        None
    }
}

fn emit_helper_event(evt: &HookEvent) {
    if let Ok(line) = serde_json::to_string(evt) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

unsafe extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code < 0 {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let kb = &*(l_param.0 as *const KBDLLHOOKSTRUCT);
    let vk = kb.vkCode as u16;
    let msg = w_param.0 as u32;
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

    if !is_down && !is_up {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let alt_down = (kb.flags.0 & LLKHF_ALTDOWN_FLAG) != 0
        || is_vk_down(VK_MENU.0)
        || is_vk_down(VK_LMENU.0)
        || is_vk_down(VK_RMENU.0);
    let ctrl_down =
        is_vk_down(VK_CONTROL.0) || is_vk_down(VK_LCONTROL.0) || is_vk_down(VK_RCONTROL.0);
    let shift_down =
        is_vk_down(VK_SHIFT.0) || is_vk_down(VK_LSHIFT.0) || is_vk_down(VK_RSHIFT.0);
    let swap_ctrl_win = SWAP_CTRL_WIN.load(Ordering::Relaxed);

    // Always complete keyup for any shortcut key whose keydown we swallowed.
    if is_up {
        if let Some(slot) = swallowed_slot(vk) {
            if slot.swap(false, Ordering::Relaxed) {
                let (code, key) = map_vk_to_w3c(vk, swap_ctrl_win);
                if !code.is_empty() {
                    emit_helper_event(&HookEvent::Key {
                        action: "keyup".into(),
                        code: code.to_string(),
                        key: key.to_string(),
                        ctrl: ctrl_down,
                        alt: alt_down,
                        shift: shift_down,
                        meta: false,
                    });
                }
                return LRESULT(1);
            }
        }
    }

    if !(CAPTURE_ENABLED.load(Ordering::Relaxed) && check_session_foreground()) {
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let is_os_shortcut = (alt_down
        && (vk == VK_TAB.0 || vk == VK_F4.0 || vk == VK_SPACE.0 || vk == VK_ESCAPE.0))
        || (ctrl_down && vk == VK_ESCAPE.0);

    if is_os_shortcut {
        if is_down {
            if let Some(slot) = swallowed_slot(vk) {
                slot.store(true, Ordering::Relaxed);
            }
        }
        let (code, key) = map_vk_to_w3c(vk, swap_ctrl_win);
        if !code.is_empty() {
            emit_helper_event(&HookEvent::Key {
                action: if is_down { "keydown" } else { "keyup" }.into(),
                code: code.to_string(),
                key: key.to_string(),
                ctrl: ctrl_down,
                alt: alt_down,
                shift: shift_down,
                meta: false,
            });
            return LRESULT(1);
        }
    }

    CallNextHookEx(None, n_code, w_param, l_param)
}

fn map_vk_to_w3c(vk: u16, swap_ctrl_win: bool) -> (&'static str, &'static str) {
    match vk {
        0x5B => {
            if swap_ctrl_win {
                ("ControlLeft", "Control")
            } else {
                ("MetaLeft", "Meta")
            }
        }
        0x5C => {
            if swap_ctrl_win {
                ("ControlRight", "Control")
            } else {
                ("MetaRight", "Meta")
            }
        }
        0xA2 => {
            if swap_ctrl_win {
                ("MetaLeft", "Meta")
            } else {
                ("ControlLeft", "Control")
            }
        }
        0xA3 => {
            if swap_ctrl_win {
                ("MetaRight", "Meta")
            } else {
                ("ControlRight", "Control")
            }
        }
        0xA0 => ("ShiftLeft", "Shift"),
        0xA1 => ("ShiftRight", "Shift"),
        0xA4 => ("AltLeft", "Alt"),
        0xA5 => ("AltRight", "Alt"),
        0x08 => ("Backspace", "Backspace"),
        0x09 => ("Tab", "Tab"),
        0x0D => ("Enter", "Enter"),
        0x1B => ("Escape", "Escape"),
        0x20 => ("Space", " "),
        0x21 => ("PageUp", "PageUp"),
        0x22 => ("PageDown", "PageDown"),
        0x23 => ("End", "End"),
        0x24 => ("Home", "Home"),
        0x25 => ("ArrowLeft", "ArrowLeft"),
        0x26 => ("ArrowUp", "ArrowUp"),
        0x27 => ("ArrowRight", "ArrowRight"),
        0x28 => ("ArrowDown", "ArrowDown"),
        0x2D => ("Insert", "Insert"),
        0x2E => ("Delete", "Delete"),
        0x30 => ("Digit0", "0"),
        0x31 => ("Digit1", "1"),
        0x32 => ("Digit2", "2"),
        0x33 => ("Digit3", "3"),
        0x34 => ("Digit4", "4"),
        0x35 => ("Digit5", "5"),
        0x36 => ("Digit6", "6"),
        0x37 => ("Digit7", "7"),
        0x38 => ("Digit8", "8"),
        0x39 => ("Digit9", "9"),
        0x41 => ("KeyA", "a"),
        0x42 => ("KeyB", "b"),
        0x43 => ("KeyC", "c"),
        0x44 => ("KeyD", "d"),
        0x45 => ("KeyE", "e"),
        0x46 => ("KeyF", "f"),
        0x47 => ("KeyG", "g"),
        0x48 => ("KeyH", "h"),
        0x49 => ("KeyI", "i"),
        0x4A => ("KeyJ", "j"),
        0x4B => ("KeyK", "k"),
        0x4C => ("KeyL", "l"),
        0x4D => ("KeyM", "m"),
        0x4E => ("KeyN", "n"),
        0x4F => ("KeyO", "o"),
        0x50 => ("KeyP", "p"),
        0x51 => ("KeyQ", "q"),
        0x52 => ("KeyR", "r"),
        0x53 => ("KeyS", "s"),
        0x54 => ("KeyT", "t"),
        0x55 => ("KeyU", "u"),
        0x56 => ("KeyV", "v"),
        0x57 => ("KeyW", "w"),
        0x58 => ("KeyX", "x"),
        0x59 => ("KeyY", "y"),
        0x5A => ("KeyZ", "z"),
        0x70 => ("F1", "F1"),
        0x71 => ("F2", "F2"),
        0x72 => ("F3", "F3"),
        0x73 => ("F4", "F4"),
        0x74 => ("F5", "F5"),
        0x75 => ("F6", "F6"),
        0x76 => ("F7", "F7"),
        0x77 => ("F8", "F8"),
        0x78 => ("F9", "F9"),
        0x79 => ("F10", "F10"),
        0x7A => ("F11", "F11"),
        0x7B => ("F12", "F12"),
        0xBA => ("Semicolon", ";"),
        0xBB => ("Equal", "="),
        0xBC => ("Comma", ","),
        0xBD => ("Minus", "-"),
        0xBE => ("Period", "."),
        0xBF => ("Slash", "/"),
        0xC0 => ("Backquote", "`"),
        0xDB => ("BracketLeft", "["),
        0xDC => ("Backslash", "\\"),
        0xDD => ("BracketRight", "]"),
        0xDE => ("Quote", "'"),
        _ => ("", ""),
    }
}
