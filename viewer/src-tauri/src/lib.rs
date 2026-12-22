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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct SavedWindowBounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    #[serde(default)]
    maximized: bool,
}

#[derive(Clone, Debug)]
struct SessionState {
    url: String,
    bounds_key: String,
    hwnd: isize,
    capture_enabled: bool,
    swap_ctrl_win: bool,
    last_normal_bounds: Option<(i32, i32, u32, u32)>,
}

static SESSIONS: OnceLock<Mutex<HashMap<String, SessionState>>> = OnceLock::new();
static ACTIVE_SESSION: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static BOUNDS_IO_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

fn sessions_map() -> &'static Mutex<HashMap<String, SessionState>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bounds_io_lock() -> &'static Mutex<()> {
    BOUNDS_IO_LOCK.get_or_init(|| Mutex::new(()))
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

fn clipboard_temp_root() -> std::path::PathBuf {
    std::env::temp_dir().join("TailRemoteClipboard")
}

fn session_clipboard_dir(label: &str) -> std::path::PathBuf {
    clipboard_temp_root().join(label)
}

fn cleanup_session_clipboard_dir(label: &str) {
    let dir = session_clipboard_dir(label);
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
        append_debug_log(&format!("clipboard: cleaned up {}", dir.display()));
    }
    let root = clipboard_temp_root();
    let _ = std::fs::remove_dir(&root);
}

fn append_debug_log(msg: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("tailremote-desktop.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

#[cfg(target_os = "windows")]
fn copy_file_to_clipboard(owner_hwnd: isize, path: &std::path::Path) -> bool {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, GlobalFree, HANDLE, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
    };

    #[repr(C)]
    struct DropFiles {
        p_files: u32,
        pt_x: i32,
        pt_y: i32,
        f_nc: i32,
        f_wide: i32,
    }

    const CF_HDROP: u32 = 15;
    const DROPEFFECT_COPY: u32 = 1;

    let path_str = path.to_string_lossy();
    let clean_str = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str);
    let mut wide: Vec<u16> = std::ffi::OsStr::new(clean_str).encode_wide().collect();
    if wide.is_empty() {
        append_debug_log("clipboard: empty path");
        return false;
    }
    wide.push(0);
    wide.push(0);

    let header_size = std::mem::size_of::<DropFiles>();
    let total_bytes = header_size + wide.len() * std::mem::size_of::<u16>();
    let hwnd = HWND(owner_hwnd as *mut c_void);

    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(hwnd).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        if !opened {
            append_debug_log(&format!(
                "clipboard: OpenClipboard(hwnd={owner_hwnd}) failed err={:?}",
                GetLastError()
            ));
            return false;
        }

        if let Err(e) = EmptyClipboard() {
            append_debug_log(&format!("clipboard: EmptyClipboard failed: {e:?}"));
        }

        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes) else {
            let _ = CloseClipboard();
            append_debug_log("clipboard: GlobalAlloc failed");
            return false;
        };

        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            append_debug_log("clipboard: GlobalLock failed");
            return false;
        }

        let hdr = DropFiles {
            p_files: header_size as u32,
            pt_x: 0,
            pt_y: 0,
            f_nc: 0,
            f_wide: 1,
        };
        std::ptr::copy_nonoverlapping(
            &hdr as *const DropFiles as *const u8,
            ptr as *mut u8,
            header_size,
        );
        std::ptr::copy_nonoverlapping(
            wide.as_ptr() as *const u8,
            (ptr as *mut u8).add(header_size),
            wide.len() * std::mem::size_of::<u16>(),
        );
        let _ = GlobalUnlock(hmem);

        if let Err(e) = SetClipboardData(CF_HDROP, HANDLE(hmem.0)) {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            append_debug_log(&format!("clipboard: SetClipboardData(CF_HDROP) failed: {e:?}"));
            return false;
        }

        let fmt_name: Vec<u16> = "Preferred DropEffect\0".encode_utf16().collect();
        let effect_fmt = RegisterClipboardFormatW(PCWSTR(fmt_name.as_ptr()));
        if effect_fmt != 0 {
            if let Ok(heff) =
                GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, std::mem::size_of::<u32>())
            {
                let eptr = GlobalLock(heff);
                if !eptr.is_null() {
                    *(eptr as *mut u32) = DROPEFFECT_COPY;
                    let _ = GlobalUnlock(heff);
                    if SetClipboardData(effect_fmt, HANDLE(heff.0)).is_err() {
                        let _ = GlobalFree(heff);
                    }
                } else {
                    let _ = GlobalFree(heff);
                }
            }
        }

        let _ = CloseClipboard();
        append_debug_log(&format!("clipboard: copied CF_HDROP ok: {clean_str}"));
        true
    }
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

fn normalize_bounds_key(raw_url: &str) -> String {
    if let Ok(u) = url::Url::parse(raw_url) {
        let scheme = u.scheme().to_ascii_lowercase();
        if let Some(host) = u.host_str() {
            let host_lower = host.to_ascii_lowercase();
            if let Some(port) = u.port() {
                return format!("{scheme}://{host_lower}:{port}");
            }
            return format!("{scheme}://{host_lower}");
        }
    }
    raw_url.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn window_bounds_file_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("설정 폴더 경로 조회 실패: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("설정 폴더 생성 실패: {e}"))?;
    Ok(dir.join("window_bounds.json"))
}

fn load_window_bounds(app: &tauri::AppHandle) -> HashMap<String, SavedWindowBounds> {
    let _guard = bounds_io_lock().lock().ok();
    let Ok(path) = window_bounds_file_path(app) else {
        return HashMap::new();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_window_bounds_entry(app: &tauri::AppHandle, key: &str, bounds: SavedWindowBounds) {
    if bounds.width < 320 || bounds.height < 240 {
        return;
    }
    let _guard = bounds_io_lock().lock().ok();
    let Ok(path) = window_bounds_file_path(app) else {
        return;
    };
    let mut map: HashMap<String, SavedWindowBounds> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    map.insert(key.to_string(), bounds);
    if let Ok(json) = serde_json::to_string_pretty(&map) {
        let _ = std::fs::write(path, json);
    }
}

fn is_bounds_visible_on_monitors(
    win: &tauri::WebviewWindow,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> bool {
    let Ok(monitors) = win.available_monitors() else {
        return true;
    };
    if monitors.is_empty() {
        return true;
    }
    let right = x.saturating_add(width as i32);
    let bottom = y.saturating_add(height as i32);
    monitors.iter().any(|m| {
        let mp = m.position();
        let ms = m.size();
        let mr = mp.x.saturating_add(ms.width as i32);
        let mb = mp.y.saturating_add(ms.height as i32);
        let overlap_x = right.min(mr) - x.max(mp.x);
        let overlap_y = bottom.min(mb) - y.max(mp.y);
        overlap_x >= 80 && overlap_y >= 40
    })
}

fn update_session_normal_bounds(window: &tauri::Window, label: &str) {
    if window.is_minimized().unwrap_or(false) || window.is_maximized().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) else {
        return;
    };
    if size.width < 320 || size.height < 240 {
        return;
    }
    if let Ok(mut map) = sessions_map().lock() {
        if let Some(st) = map.get_mut(label) {
            st.last_normal_bounds = Some((pos.x, pos.y, size.width, size.height));
        }
    }
}

fn persist_bounds_values(
    app: &tauri::AppHandle,
    st: &SessionState,
    maximized: bool,
    minimized: bool,
    pos: Option<tauri::PhysicalPosition<i32>>,
    size: Option<tauri::PhysicalSize<u32>>,
) {
    let normal = if !minimized && !maximized {
        match (pos, size) {
            (Some(p), Some(s)) if s.width >= 320 && s.height >= 240 => {
                Some((p.x, p.y, s.width, s.height))
            }
            _ => st.last_normal_bounds,
        }
    } else {
        st.last_normal_bounds
    };
    if let Some((x, y, width, height)) = normal {
        save_window_bounds_entry(
            app,
            &st.bounds_key,
            SavedWindowBounds {
                x,
                y,
                width,
                height,
                maximized,
            },
        );
    }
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
async fn get_tailscale_status() -> Result<tailscale::TailscaleOverview, String> {
    tauri::async_runtime::spawn_blocking(tailscale::get_status)
        .await
        .map_err(|e| format!("Tailscale 상태 조회 실패: {e}"))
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
    let bounds_key = normalize_bounds_key(&url);
    let saved_bounds = load_window_bounds(&app).get(&bounds_key).cloned();

    let dl_app = app.clone();
    let dl_label = label.clone();
    let last_download_dest: std::sync::Arc<Mutex<Option<std::path::PathBuf>>> =
        std::sync::Arc::new(Mutex::new(None));
    let win = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(parsed))
        .title(format!("TailRemote — {title_label}"))
        .inner_size(1440.0, 900.0)
        .visible(false)
        .background_color(tauri::window::Color(9, 12, 18, 255))
        .initialization_script(INJECT_JS)
        .on_download(move |webview, event| {
            match event {
                DownloadEvent::Requested { url, destination } => {
                    append_debug_log(&format!(
                        "download Requested: url={url} dest={}",
                        destination.display()
                    ));
                    let dl_dir = session_clipboard_dir(&dl_label);
                    let _ = std::fs::create_dir_all(&dl_dir);
                    if let Some(name) = destination.file_name() {
                        let target = unique_download_path(&dl_dir, name);
                        append_debug_log(&format!(
                            "download target set: {}",
                            target.display()
                        ));
                        if let Ok(mut guard) = last_download_dest.lock() {
                            *guard = Some(target.clone());
                        }
                        *destination = target;
                    }
                }
                DownloadEvent::Finished { path, success, .. } => {
                    append_debug_log(&format!(
                        "download Finished: success={success} path={path:?}"
                    ));
                    if success {
                        let saved = path.or_else(|| {
                            last_download_dest.lock().ok().and_then(|mut g| g.take())
                        });
                        #[cfg(target_os = "windows")]
                        if let Some(saved_path) = saved {
                            if saved_path.exists() {
                                let owner_hwnd = dl_app
                                    .get_webview_window(&dl_label)
                                    .and_then(|w| w.hwnd().ok())
                                    .or_else(|| {
                                        dl_app
                                            .get_webview_window("main")
                                            .and_then(|w| w.hwnd().ok())
                                    })
                                    .map(|h| h.0 as isize)
                                    .unwrap_or(0);
                                let copied = copy_file_to_clipboard(owner_hwnd, &saved_path);
                                let fname = saved_path
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("file");
                                let msg = if copied {
                                    format!("클립보드에 복사됨 (Ctrl+V): {fname}")
                                } else {
                                    format!("다운로드됨 (클립보드 복사 실패): {fname}")
                                };
                                if let Ok(json_msg) = serde_json::to_string(&msg) {
                                    let js = format!(
                                        "window.__tailremoteShowLocalToast && window.__tailremoteShowLocalToast({json_msg});"
                                    );
                                    let _ = webview.eval(&js);
                                }
                            } else {
                                append_debug_log(&format!(
                                    "download Finished but file missing: {}",
                                    saved_path.display()
                                ));
                            }
                        }
                        #[cfg(not(target_os = "windows"))]
                        let _ = saved;
                    }
                }
                _ => {}
            }
            true
        })
        .build()
        .map_err(|e| e.to_string())?;

    let mut initial_normal_bounds: Option<(i32, i32, u32, u32)> = None;
    if let Some(ref b) = saved_bounds {
        if b.width >= 320 && b.height >= 240 {
            let _ = win.set_size(tauri::PhysicalSize::new(b.width, b.height));
            if is_bounds_visible_on_monitors(&win, b.x, b.y, b.width, b.height) {
                let _ = win.set_position(tauri::PhysicalPosition::new(b.x, b.y));
                // Re-apply size in case moving to another monitor changed DPI scale.
                let _ = win.set_size(tauri::PhysicalSize::new(b.width, b.height));
                initial_normal_bounds = Some((b.x, b.y, b.width, b.height));
            } else {
                let _ = win.center();
            }
        }
        if b.maximized {
            let _ = win.maximize();
        }
    }
    let _ = win.show();
    if initial_normal_bounds.is_none() {
        if let (Ok(pos), Ok(size)) = (win.outer_position(), win.inner_size()) {
            if size.width >= 320 && size.height >= 240 {
                initial_normal_bounds = Some((pos.x, pos.y, size.width, size.height));
            }
        }
    }

    #[cfg(target_os = "windows")]
    let raw_hwnd = win.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(target_os = "windows"))]
    let raw_hwnd = 0isize;

    if let Ok(mut map) = sessions_map().lock() {
        map.insert(
            label.clone(),
            SessionState {
                url,
                bounds_key,
                hwnd: raw_hwnd,
                capture_enabled: capture_on_connect,
                swap_ctrl_win,
                last_normal_bounds: initial_normal_bounds,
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

#[cfg(target_os = "windows")]
static SINGLE_INSTANCE_LOCK: OnceLock<std::fs::File> = OnceLock::new();
#[cfg(target_os = "windows")]
static SINGLE_INSTANCE_HANDLE: OnceLock<isize> = OnceLock::new();

#[cfg(target_os = "windows")]
fn focus_existing_main_window() {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };
    let title: Vec<u16> = "TailRemote Desktop\0".encode_utf16().collect();
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(target_os = "windows")]
fn ensure_single_instance() -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
    };
    use windows::Win32::System::Threading::CreateMutexW;

    // 1) Exclusive file lock (works across elevated & non-elevated launches of the same user)
    let lock_path = std::env::temp_dir().join("tailremote-desktop.lock");
    match std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .share_mode(0)
        .open(&lock_path)
    {
        Ok(file) => {
            let _ = SINGLE_INSTANCE_LOCK.set(file);
        }
        Err(e) => {
            append_debug_log(&format!("single_instance: lock file busy ({e}) -> exiting"));
            focus_existing_main_window();
            return false;
        }
    }

    // 2) Secondary named mutex guard (also catches ERROR_ACCESS_DENIED from elevated instances)
    let mutex_name: Vec<u16> = "Local\\TailRemoteDesktop.SingleInstance\0"
        .encode_utf16()
        .collect();
    unsafe {
        match CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    append_debug_log("single_instance: mutex ERROR_ALREADY_EXISTS -> exiting");
                    focus_existing_main_window();
                    let _ = CloseHandle(handle);
                    return false;
                }
                let _ = SINGLE_INSTANCE_HANDLE.set(handle.0 as isize);
            }
            Err(e) => {
                if e.code() == ERROR_ACCESS_DENIED.to_hresult() {
                    append_debug_log("single_instance: mutex ERROR_ACCESS_DENIED -> exiting");
                    focus_existing_main_window();
                    return false;
                }
            }
        }
    }
    append_debug_log("single_instance: acquired primary lock");
    true
}

#[cfg(not(target_os = "windows"))]
fn ensure_single_instance() -> bool {
    true
}

pub fn run() {
    if keyhook::run_helper_if_requested() {
        return;
    }

    if !ensure_single_instance() {
        return;
    }

    let _ = std::fs::remove_dir_all(clipboard_temp_root());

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
                    "quit" => {
                        let snapshot: Vec<(String, SessionState)> = sessions_map()
                            .lock()
                            .ok()
                            .map(|map| map.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                            .unwrap_or_default();
                        for (lbl, st) in snapshot {
                            if let Some(w) = app.get_webview_window(&lbl) {
                                persist_bounds_values(
                                    app,
                                    &st,
                                    w.is_maximized().unwrap_or(false),
                                    w.is_minimized().unwrap_or(false),
                                    w.outer_position().ok(),
                                    w.inner_size().ok(),
                                );
                            }
                        }
                        let _ = std::fs::remove_dir_all(clipboard_temp_root());
                        app.exit(0);
                    }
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
                    #[cfg(target_os = "windows")]
                    if let Ok(hwnd) = window.hwnd() {
                        use windows::Win32::Foundation::HWND;
                        use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
                        unsafe {
                            let _ = ShowWindow(HWND(hwnd.0), SW_HIDE);
                        }
                    }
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
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    update_session_normal_bounds(window, &label);
                }
                WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                    cleanup_session_clipboard_dir(&label);
                    let removed = sessions_map()
                        .lock()
                        .ok()
                        .and_then(|mut map| map.remove(&label));
                    let Some(st) = removed else {
                        return;
                    };
                    persist_bounds_values(
                        window.app_handle(),
                        &st,
                        window.is_maximized().unwrap_or(false),
                        window.is_minimized().unwrap_or(false),
                        window.outer_position().ok(),
                        window.inner_size().ok(),
                    );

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
