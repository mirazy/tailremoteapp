mod keyhook;

use keyhook::HookEvent;
use std::sync::mpsc;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

const INJECT_JS: &str = include_str!("inject.js");

#[tauri::command]
fn set_capture(enabled: bool) -> bool {
    keyhook::set_capture_enabled(enabled);
    enabled
}

#[tauri::command]
fn get_capture() -> bool {
    keyhook::is_capture_enabled()
}

#[tauri::command]
fn set_swap_ctrl_win(swap: bool) -> bool {
    keyhook::set_swap_ctrl_win(swap);
    swap
}

#[tauri::command]
fn connect_host(
    app: tauri::AppHandle,
    url: String,
    capture_on_connect: bool,
    swap_ctrl_win: bool,
) -> Result<(), String> {
    let parsed = url::Url::parse(&url).map_err(|e| format!("Invalid URL: {e}"))?;
    keyhook::set_swap_ctrl_win(swap_ctrl_win);
    keyhook::set_capture_enabled(capture_on_connect);

    if let Some(existing) = app.get_webview_window("session") {
        let _ = existing.close();
    }

    let win = WebviewWindowBuilder::new(&app, "session", WebviewUrl::External(parsed))
        .title(format!("TailRemote — {url}"))
        .inner_size(1440.0, 900.0)
        .initialization_script(INJECT_JS)
        .build()
        .map_err(|e| e.to_string())?;

    let _ = win.set_focus();
    Ok(())
}

pub fn run() {
    let (tx, rx) = mpsc::channel::<HookEvent>();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            set_capture,
            get_capture,
            set_swap_ctrl_win,
            connect_host
        ])
        .setup(move |app| {
            keyhook::start_hook(tx);

            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("keyhook-dispatcher".into())
                .spawn(move || {
                    while let Ok(event) = rx.recv() {
                        let Some(win) = handle.get_webview_window("session") else {
                            continue;
                        };
                        if let Ok(json) = serde_json::to_string(&event) {
                            let script = format!(
                                "window.__tailremoteNativeEvent && window.__tailremoteNativeEvent({json});"
                            );
                            let _ = win.eval(&script);
                        }
                    }
                })
                .expect("failed to spawn keyhook dispatcher");

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "session" {
                return;
            }
            match event {
                WindowEvent::Focused(focused) => {
                    keyhook::set_window_focused(*focused);
                    if !focused {
                        let _ = window.eval(
                            "window.__tailremoteNativeEvent && window.__tailremoteNativeEvent({\"kind\":\"release_all\"});",
                        );
                    }
                }
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                    keyhook::set_window_focused(false);
                    keyhook::set_capture_enabled(false);
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running TailRemote Viewer");
}
