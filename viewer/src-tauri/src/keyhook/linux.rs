use super::{is_active, HookEvent};
use std::sync::mpsc::Sender;

/// Linux keyboard capture backend (Wayland Shortcuts Inhibitor / X11 XGrabKeyboard).
pub fn start(_tx: Sender<HookEvent>) {
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into());
    eprintln!(
        "[keyhook/linux] Linux keyhook stub loaded (session={session_type}, active={}).",
        is_active()
    );
}
