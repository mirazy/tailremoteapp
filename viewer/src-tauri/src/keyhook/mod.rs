use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::Sender;

pub static CAPTURE_ENABLED: AtomicBool = AtomicBool::new(false);
pub static WINDOW_FOCUSED: AtomicBool = AtomicBool::new(false);
pub static SWAP_CTRL_WIN: AtomicBool = AtomicBool::new(false);
pub static SESSION_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HookEvent {
    Key {
        action: &'static str,
        code: String,
        key: String,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
    },
    CaptureChanged {
        enabled: bool,
    },
    ReleaseAll,
}

pub fn set_capture_enabled(enabled: bool) {
    CAPTURE_ENABLED.store(enabled, Ordering::SeqCst);
}

pub fn is_capture_enabled() -> bool {
    CAPTURE_ENABLED.load(Ordering::SeqCst)
}

pub fn set_window_focused(focused: bool) {
    WINDOW_FOCUSED.store(focused, Ordering::SeqCst);
}

pub fn set_session_hwnd(hwnd: isize) {
    SESSION_HWND.store(hwnd, Ordering::SeqCst);
}

pub fn set_swap_ctrl_win(swap: bool) {
    SWAP_CTRL_WIN.store(swap, Ordering::SeqCst);
}

#[allow(dead_code)]
pub fn is_active() -> bool {
    CAPTURE_ENABLED.load(Ordering::Relaxed) && WINDOW_FOCUSED.load(Ordering::Relaxed)
}

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod linux;

pub fn start_hook(tx: Sender<HookEvent>) {
    #[cfg(target_os = "windows")]
    windows::start(tx);

    #[cfg(target_os = "macos")]
    macos::start(tx);

    #[cfg(target_os = "linux")]
    linux::start(tx);
}

pub fn attach_session_window(hwnd: isize) {
    #[cfg(target_os = "windows")]
    windows::attach_session_raw_input(hwnd);
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd;
}

pub fn activate_session_window(hwnd: isize, capture_enabled: bool) {
    #[cfg(target_os = "windows")]
    windows::activate_session_raw_input(hwnd, capture_enabled);
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd, capture_enabled);
}

pub fn detach_session_window(hwnd: isize) {
    #[cfg(target_os = "windows")]
    windows::detach_session_raw_input(hwnd);
    #[cfg(not(target_os = "windows"))]
    let _ = hwnd;
}
