use super::{is_active, HookEvent};
use std::sync::mpsc::Sender;

/// macOS keyboard capture backend (CGEventTap).
pub fn start(_tx: Sender<HookEvent>) {
    eprintln!(
        "[keyhook/macos] macOS CGEventTap stub loaded (active={}).",
        is_active()
    );
}
