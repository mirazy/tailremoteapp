use super::{is_active, set_capture_enabled, HookEvent, CAPTURE_ENABLED, SWAP_CTRL_WIN};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_F4, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

static HOOK_TX: OnceLock<Sender<HookEvent>> = OnceLock::new();
static WIN_LEFT_HELD: AtomicBool = AtomicBool::new(false);
static WIN_RIGHT_HELD: AtomicBool = AtomicBool::new(false);
static LAST_RCTRL_UP_MS: AtomicU64 = AtomicU64::new(0);
static RCTRL_IS_DOWN: AtomicBool = AtomicBool::new(false);

const DOUBLE_TAP_MS: u64 = 350;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_vk_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

pub fn start(tx: Sender<HookEvent>) {
    let _ = HOOK_TX.set(tx);

    std::thread::Builder::new()
        .name("win32-keyhook".into())
        .spawn(|| unsafe {
            let hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), None, 0) {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("[keyhook/windows] SetWindowsHookExW failed: {e}");
                    return;
                }
            };

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let _ = UnhookWindowsHookEx(hook);
        })
        .expect("failed to spawn Windows keyboard hook thread");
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

    // Escape hatch: Double-tap Right Ctrl toggles Capture Mode ON/OFF when focused.
    if vk == VK_RCONTROL.0 {
        if is_down {
            RCTRL_IS_DOWN.store(true, Ordering::Relaxed);
        } else if is_up && RCTRL_IS_DOWN.swap(false, Ordering::Relaxed) {
            let now = now_ms();
            let prev = LAST_RCTRL_UP_MS.swap(now, Ordering::Relaxed);
            if now.saturating_sub(prev) <= DOUBLE_TAP_MS && super::WINDOW_FOCUSED.load(Ordering::Relaxed) {
                let next = !CAPTURE_ENABLED.load(Ordering::SeqCst);
                set_capture_enabled(next);
                WIN_LEFT_HELD.store(false, Ordering::Relaxed);
                WIN_RIGHT_HELD.store(false, Ordering::Relaxed);
                if let Some(tx) = HOOK_TX.get() {
                    let _ = tx.send(HookEvent::ReleaseAll);
                    let _ = tx.send(HookEvent::CaptureChanged { enabled: next });
                }
                return LRESULT(1);
            }
        }
    }

    if !is_active() {
        WIN_LEFT_HELD.store(false, Ordering::Relaxed);
        WIN_RIGHT_HELD.store(false, Ordering::Relaxed);
        return CallNextHookEx(None, n_code, w_param, l_param);
    }

    let alt_down = is_vk_down(VK_MENU.0) || is_vk_down(VK_LMENU.0) || is_vk_down(VK_RMENU.0);
    let ctrl_down = is_vk_down(VK_CONTROL.0) || is_vk_down(VK_LCONTROL.0) || is_vk_down(VK_RCONTROL.0);
    let shift_down = is_vk_down(VK_SHIFT.0) || is_vk_down(VK_LSHIFT.0) || is_vk_down(VK_RSHIFT.0);
    let swap_ctrl_win = SWAP_CTRL_WIN.load(Ordering::Relaxed);

    if vk == VK_LWIN.0 {
        WIN_LEFT_HELD.store(is_down, Ordering::Relaxed);
    } else if vk == VK_RWIN.0 {
        WIN_RIGHT_HELD.store(is_down, Ordering::Relaxed);
    }

    let win_held = WIN_LEFT_HELD.load(Ordering::Relaxed) || WIN_RIGHT_HELD.load(Ordering::Relaxed);

    let is_win_key = vk == VK_LWIN.0 || vk == VK_RWIN.0;
    let is_os_shortcut = (alt_down && (vk == VK_TAB.0 || vk == VK_F4.0 || vk == VK_SPACE.0 || vk == VK_ESCAPE.0))
        || (ctrl_down && vk == VK_ESCAPE.0);
    let is_swapped_ctrl = swap_ctrl_win && (vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0);

    if is_win_key || win_held || is_os_shortcut || is_swapped_ctrl {
        let (code, key) = map_vk_to_w3c(vk, swap_ctrl_win);
        if !code.is_empty() {
            let (out_ctrl, out_meta) = if swap_ctrl_win {
                (win_held, ctrl_down)
            } else {
                (ctrl_down, win_held)
            };

            if let Some(tx) = HOOK_TX.get() {
                let _ = tx.send(HookEvent::Key {
                    action: if is_down { "keydown" } else { "keyup" },
                    code: code.to_string(),
                    key: key.to_string(),
                    ctrl: out_ctrl,
                    alt: alt_down,
                    shift: shift_down,
                    meta: out_meta,
                });
            }
            return LRESULT(1);
        }
    }

    CallNextHookEx(None, n_code, w_param, l_param)
}

fn map_vk_to_w3c(vk: u16, swap_ctrl_win: bool) -> (&'static str, &'static str) {
    match vk {
        0x5B => if swap_ctrl_win { ("ControlLeft", "Control") } else { ("MetaLeft", "Meta") },
        0x5C => if swap_ctrl_win { ("ControlRight", "Control") } else { ("MetaRight", "Meta") },
        0xA2 => if swap_ctrl_win { ("MetaLeft", "Meta") } else { ("ControlLeft", "Control") },
        0xA3 => if swap_ctrl_win { ("MetaRight", "Meta") } else { ("ControlRight", "Control") },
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
