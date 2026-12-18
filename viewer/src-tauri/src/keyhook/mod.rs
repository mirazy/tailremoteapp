use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

pub static CAPTURE_ENABLED: AtomicBool = AtomicBool::new(false);
pub static WINDOW_FOCUSED: AtomicBool = AtomicBool::new(false);
pub static SWAP_CTRL_WIN: AtomicBool = AtomicBool::new(false);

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

pub fn set_swap_ctrl_win(swap: bool) {
    SWAP_CTRL_WIN.store(swap, Ordering::SeqCst);
}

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
