mod keyhook;
mod tailscale;

use keyhook::HookEvent;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::DownloadEvent,
    Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent,
};

const INJECT_JS: &str = include_str!("inject.js");

#[derive(Clone, Debug)]
struct SessionState {
    url: String,
    hwnd: isize,
    capture_enabled: bool,
    swap_ctrl_win: bool,
}

static SESSIONS: OnceLock<Mutex<HashMap<String, SessionState>>> = OnceLock::new();
static ACTIVE_SESSION: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

fn sessions_map() -> &'static Mutex<HashMap<String, SessionState>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn active_session_slot() -> &'static Mutex<Option<String>> {
    ACTIVE_SESSION.get_or_init(|| Mutex::new(None))
}

fn is_session_label(label: &str) -> bool {
    label.starts_with("session-")
}

fn unique_download_path(dir: &std::path::Path, filename: &std::ffi::OsStr) -> std::path::PathBuf {
    let initial = dir.join(filename);
    if !initial.exists() {
        return initial;
    }
    let stem = std::path::Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = std::path::Path::new(filename)
        .extension()
        .and_then(|s| s.to_str());
    for idx in 1..1000u32 {
        let candidate = match ext {
            Some(e) if !e.is_empty() => dir.join(format!("{stem} ({idx}).{e}")),
            _ => dir.join(format!("{stem} ({idx})")),
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    initial
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn aliases_file_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("설정 폴더 경로 조회 실패: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("설정 폴더 생성 실패: {e}"))?;
    Ok(dir.join("device_aliases.json"))
}

fn load_aliases(app: &tauri::AppHandle) -> HashMap<String, String> {
    let Ok(path) = aliases_file_path(app) else {
        return HashMap::new();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

#[tauri::command]
fn get_device_aliases(app: tauri::AppHandle) -> HashMap<String, String> {
    load_aliases(&app)
}

#[tauri::command]
fn set_device_alias(
    app: tauri::AppHandle,
    device_key: String,
    alias: String,
) -> Result<HashMap<String, String>, String> {
    let key = device_key.trim().to_string();
    if key.is_empty() {
        return Err("기기 식별자가 비어 있습니다.".into());
    }
    let mut map = load_aliases(&app);
    let trimmed = alias.trim().to_string();
    if trimmed.is_empty() {
        map.remove(&key);
    } else {
        map.insert(key, trimmed);
    }
    let path = aliases_file_path(&app)?;
    let json = serde_json::to_string_pretty(&map).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| format!("별칭 저장 실패: {e}"))?;
    Ok(map)
}

#[tauri::command]
fn get_tailscale_status() -> tailscale::TailscaleOverview {
    tailscale::get_status()
}

#[tauri::command]
fn launch_tailscale_login() -> Result<String, String> {
    tailscale::trigger_login()
}

#[tauri::command]
fn open_tailscale_dns_settings() -> Result<(), String> {
    tailscale::open_dns_settings()
}

#[tauri::command]
fn set_capture(enabled: bool) -> bool {
    keyhook::set_capture_enabled(enabled);
    if let Ok(active) = active_session_slot().lock() {
        if let Some(label) = active.as_deref() {
            if let Ok(mut map) = sessions_map().lock() {
                if let Some(st) = map.get_mut(label) {
                    st.capture_enabled = enabled;
                }
            }
        }
    }
    enabled
}

#[tauri::command]
fn get_capture() -> bool {
    keyhook::is_capture_enabled()
}

#[tauri::command]
fn set_swap_ctrl_win(swap: bool) -> bool {
    keyhook::set_swap_ctrl_win(swap);
    if let Ok(active) = active_session_slot().lock() {
        if let Some(label) = active.as_deref() {
            if let Ok(mut map) = sessions_map().lock() {
                if let Some(st) = map.get_mut(label) {
                    st.swap_ctrl_win = swap;
                }
            }
        }
    }
    swap
}

#[tauri::command]
async fn connect_host(
    app: tauri::AppHandle,
    url: String,
    capture_on_connect: bool,
    swap_ctrl_win: bool,
    display_name: Option<String>,
) -> Result<(), String> {
    let parsed = url::Url::parse(&url).map_err(|e| format!("Invalid URL: {e}"))?;
    let title_label = display_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| url.clone());

    // If this exact host URL is already open, focus its existing window instead of closing others.
    let existing_label = sessions_map()
        .lock()
        .ok()
        .and_then(|map| {
            map.iter()
                .find(|(_, st)| st.url == url)
                .map(|(label, _)| label.clone())
        });

    if let Some(label) = existing_label {
        if let Some(existing_win) = app.get_webview_window(&label) {
            let _ = existing_win.set_title(&format!("TailRemote — {title_label}"));
            let _ = existing_win.unminimize();
            let _ = existing_win.show();
            let _ = existing_win.set_focus();
            return Ok(());
        } else if let Ok(mut map) = sessions_map().lock() {
            map.remove(&label);
        }
    }

    let label = format!("session-{}", NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed));

    let dl_app = app.clone();
    let win = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(parsed))
        .title(format!("TailRemote — {title_label}"))
        .inner_size(1440.0, 900.0)
        .background_color(tauri::window::Color(9, 12, 18, 255))
        .initialization_script(INJECT_JS)
        .on_download(move |_webview, event| {
            if let DownloadEvent::Requested { destination, .. } = event {
                if let Ok(dl_dir) = dl_app.path().download_dir() {
                    let _ = std::fs::create_dir_all(&dl_dir);
                    if let Some(name) = destination.file_name() {
                        *destination = unique_download_path(&dl_dir, name);
                    }
                }
            }
            true
        })
        .build()
        .map_err(|e| e.to_string())?;

    #[cfg(target_os = "windows")]
    let raw_hwnd = win.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(target_os = "windows"))]
    let raw_hwnd = 0isize;

    if let Ok(mut map) = sessions_map().lock() {
        map.insert(
            label.clone(),
            SessionState {
                url,
                hwnd: raw_hwnd,
                capture_enabled: capture_on_connect,
                swap_ctrl_win,
            },
        );
    }
    if let Ok(mut active) = active_session_slot().lock() {
        *active = Some(label);
    }

    keyhook::set_swap_ctrl_win(swap_ctrl_win);
    keyhook::set_capture_enabled(capture_on_connect);
    keyhook::set_session_hwnd(raw_hwnd);
    keyhook::set_window_focused(true);

    #[cfg(target_os = "windows")]
    if raw_hwnd != 0 {
        let _ = app.run_on_main_thread(move || {
            keyhook::attach_session_window(raw_hwnd);
        });
    }

    let _ = win.set_focus();
    Ok(())
}

pub fn run() {
    if keyhook::run_helper_if_requested() {
        return;
    }

    let (tx, rx) = mpsc::channel::<HookEvent>();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_device_aliases,
            set_device_alias,
            get_tailscale_status,
            launch_tailscale_login,
            open_tailscale_dns_settings,
            set_capture,
            get_capture,
            set_swap_ctrl_win,
            connect_host
        ])
        .setup(move |app| {
            // System tray icon + context menu ("TailRemote 열기" / "종료")
            let show_item = MenuItem::with_id(app, "show", "TailRemote 열기", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .tooltip("TailRemote Desktop")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_main_window(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            keyhook::start_hook(tx);

            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("keyhook-dispatcher".into())
                .spawn(move || {
                    while let Ok(event) = rx.recv() {
                        let active_label = active_session_slot()
                            .lock()
                            .ok()
                            .and_then(|g| g.clone());
                        let Some(label) = active_label else {
                            continue;
                        };
                        if let HookEvent::CaptureChanged { enabled } = event {
                            if let Ok(mut map) = sessions_map().lock() {
                                if let Some(st) = map.get_mut(&label) {
                                    st.capture_enabled = enabled;
                                }
                            }
                        }
                        let Some(win) = handle.get_webview_window(&label) else {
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
            let label = window.label().to_string();

            // Closing the main hub window hides it to the system tray instead of exiting.
            if label == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
                return;
            }

            if !is_session_label(&label) {
                return;
            }

            match event {
                WindowEvent::Focused(true) => {
                    let state = sessions_map()
                        .lock()
                        .ok()
                        .and_then(|map| map.get(&label).cloned());
                    if let Some(st) = state {
                        if let Ok(mut active) = active_session_slot().lock() {
                            *active = Some(label.clone());
                        }
                        keyhook::set_session_hwnd(st.hwnd);
                        keyhook::set_swap_ctrl_win(st.swap_ctrl_win);
                        keyhook::set_capture_enabled(st.capture_enabled);
                        keyhook::set_window_focused(true);

                        #[cfg(target_os = "windows")]
                        if st.hwnd != 0 {
                            let hwnd = st.hwnd;
                            let cap = st.capture_enabled;
                            let _ = window.app_handle().run_on_main_thread(move || {
                                keyhook::activate_session_window(hwnd, cap);
                            });
                        }
                    }
                }
                WindowEvent::Focused(false) => {
                    let is_active = active_session_slot()
                        .lock()
                        .ok()
                        .map(|g| g.as_deref() == Some(label.as_str()))
                        .unwrap_or(false);
                    if is_active {
                        keyhook::set_window_focused(false);
                    }
                    if let Some(webview) = window.app_handle().get_webview_window(&label) {
                        let _ = webview.eval(
                            "window.__tailremoteNativeEvent && window.__tailremoteNativeEvent({\"kind\":\"release_all\"});",
                        );
                    }
                }
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                    let removed = sessions_map()
                        .lock()
                        .ok()
                        .and_then(|mut map| map.remove(&label));
                    let Some(st) = removed else {
                        return;
                    };

                    if st.hwnd != 0 {
                        keyhook::detach_session_window(st.hwnd);
                    }

                    let was_active = active_session_slot()
                        .lock()
                        .ok()
                        .map(|mut g| {
                            if g.as_deref() == Some(label.as_str()) {
                                *g = None;
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);

                    if was_active {
                        keyhook::set_session_hwnd(0);
                        keyhook::set_window_focused(false);
                        keyhook::set_capture_enabled(false);
                    }
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running TailRemote Desktop");
}
