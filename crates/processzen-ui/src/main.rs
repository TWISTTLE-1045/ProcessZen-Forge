#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod icons;

use processzen_core::ipc::{client, IpcRequest, IpcResponse};
use processzen_core::process::win32::{apply_to_pid, enumerate_processes, read_system_stats, CpuSampler};
use processzen_core::safety::{normalize_process_name, PriorityLevel};
use processzen_core::{AppConfig, ProcessSnapshot, SystemStats};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};

const TRAY_ID: &str = "main-tray";
const TRAY_MENU_LABEL: &str = "tray-menu";
const TRAY_MENU_W: f64 = 232.0;
const TRAY_MENU_H: f64 = 200.0;

struct AppState {
    cpu_sampler: Arc<Mutex<CpuSampler>>,
    icon_cache: Arc<Mutex<HashMap<String, String>>>,
    tray_enabled: Arc<AtomicBool>,
    tray_menu_open: Arc<AtomicBool>,
}

#[derive(Serialize)]
struct DashboardState {
    stats: SystemStats,
    processes: Vec<ProcessSnapshot>,
    service_online: bool,
    config: AppConfig,
}

#[derive(Serialize)]
struct ActionResult {
    ok: bool,
    message: String,
    service_online: bool,
    config: Option<AppConfig>,
}

#[cfg(windows)]
fn acquire_single_instance_mutex() -> Option<windows::Win32::Foundation::HANDLE> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = OsStr::new("Global\\ProcessZenForge_SingleInstance")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe { CreateMutexW(None, true, PCWSTR(name.as_ptr())) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return None;
    }
    Some(handle)
}

#[tauri::command]
async fn get_dashboard_state(
    state: State<'_, AppState>,
    include_processes: Option<bool>,
) -> Result<DashboardState, String> {
    let sampler = Arc::clone(&state.cpu_sampler);
    let need_procs = include_processes.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let stats = {
            let mut guard = sampler.lock().unwrap();
            read_system_stats(&mut guard)
        };
        let processes = if need_procs {
            enumerate_processes()
        } else {
            Vec::new()
        };
        let (service_online, config) = match client::send_request(&IpcRequest::GetConfig) {
            Ok(IpcResponse::Config { config }) => (true, config),
            _ => (false, AppConfig::default()),
        };
        DashboardState {
            stats,
            processes,
            service_online,
            config,
        }
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_rule(
    process_name: String,
    affinity_mask: Option<u64>,
    priority: Option<String>,
    apply_pid: Option<u32>,
) -> ActionResult {
    let clean_name = normalize_process_name(&process_name);
    let parsed_prio = priority.as_deref().and_then(PriorityLevel::from_str_lossy);

    match client::send_request(&IpcRequest::UpsertRule {
        process_name: clean_name.clone(),
        affinity_mask,
        priority: parsed_prio,
        apply_pid,
    }) {
        Ok(IpcResponse::Ok { message, config }) => ActionResult {
            ok: true,
            message,
            service_online: true,
            config,
        },
        Ok(IpcResponse::Error { message }) => ActionResult {
            ok: false,
            message,
            service_online: true,
            config: None,
        },
        Err(_) => {
            if let Some(pid) = apply_pid {
                match apply_to_pid(pid, &clean_name, affinity_mask, parsed_prio) {
                    Ok(()) => ActionResult {
                        ok: true,
                        message: format!(
                            "Applied to '{clean_name}' directly (Service offline: rule not saved)"
                        ),
                        service_online: false,
                        config: None,
                    },
                    Err(e) => ActionResult {
                        ok: false,
                        message: e.to_string(),
                        service_online: false,
                        config: None,
                    },
                }
            } else {
                ActionResult {
                    ok: false,
                    message: "Service is offline — start Zen Forge Service to save rules."
                        .to_string(),
                    service_online: false,
                    config: None,
                }
            }
        }
        _ => ActionResult {
            ok: false,
            message: "Unexpected service response".to_string(),
            service_online: false,
            config: None,
        },
    }
}

#[tauri::command]
fn remove_rule(process_name: String) -> ActionResult {
    match client::send_request(&IpcRequest::RemoveRule { process_name }) {
        Ok(IpcResponse::Ok { message, config }) => ActionResult {
            ok: true,
            message,
            service_online: true,
            config,
        },
        Ok(IpcResponse::Error { message }) => ActionResult {
            ok: false,
            message,
            service_online: true,
            config: None,
        },
        Err(e) => ActionResult {
            ok: false,
            message: e,
            service_online: false,
            config: None,
        },
        _ => ActionResult {
            ok: false,
            message: "Unexpected response".to_string(),
            service_online: false,
            config: None,
        },
    }
}

#[tauri::command]
fn set_enforce_enabled(enabled: bool) -> ActionResult {
    match client::send_request(&IpcRequest::SetEnforceEnabled { enabled }) {
        Ok(IpcResponse::Ok { message, config }) => ActionResult {
            ok: true,
            message,
            service_online: true,
            config,
        },
        Ok(IpcResponse::Error { message }) => ActionResult {
            ok: false,
            message,
            service_online: true,
            config: None,
        },
        Err(e) => ActionResult {
            ok: false,
            message: e,
            service_online: false,
            config: None,
        },
        _ => ActionResult {
            ok: false,
            message: "Unexpected response".to_string(),
            service_online: false,
            config: None,
        },
    }
}

#[tauri::command]
async fn get_process_icons(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<HashMap<String, String>, String> {
    let icon_cache = Arc::clone(&state.icon_cache);
    tauri::async_runtime::spawn_blocking(move || {
        let mut out = HashMap::new();
        let mut missing = Vec::new();

        {
            let cache = icon_cache.lock().unwrap();
            for p in paths {
                let key = if p.is_empty() {
                    "__default__".to_string()
                } else {
                    p.to_lowercase()
                };
                if let Some(url) = cache.get(&key) {
                    out.insert(key, url.clone());
                } else if !missing.iter().any(|(k, _)| k == &key) {
                    missing.push((key, p));
                }
            }
        }

        if !missing.is_empty() {
            let mut extracted = Vec::with_capacity(missing.len());
            for (key, orig_path) in missing {
                #[cfg(windows)]
                let url = if key == "__default__" {
                    icons::win_icons::extract_icon_data_url(None)
                } else {
                    icons::win_icons::extract_icon_data_url(Some(&orig_path))
                };
                #[cfg(not(windows))]
                let url: Option<String> = None;

                if let Some(u) = url {
                    extracted.push((key, u));
                }
            }

            let mut cache = icon_cache.lock().unwrap();
            for (key, u) in extracted {
                if key == "__default__" {
                    cache.insert(key.clone(), u.clone());
                }
                out.insert(key, u);
            }
        }

        out
    })
    .await
    .map_err(|e| e.to_string())
}

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn hide_tray_menu(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.tray_menu_open.store(false, Ordering::SeqCst);
    }
    if let Some(menu_win) = app.get_webview_window(TRAY_MENU_LABEL) {
        let _ = menu_win.hide();
    }
}

#[cfg(windows)]
fn apply_noactivate_style(win: &tauri::WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    if let Ok(raw) = win.hwnd() {
        let hwnd = HWND(raw.0);
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            SetWindowLongW(
                hwnd,
                GWL_EXSTYLE,
                ex | WS_EX_NOACTIVATE.0 as i32 | WS_EX_TOOLWINDOW.0 as i32,
            );
        }
    }
}

#[cfg(windows)]
fn show_window_noactivate(win: &tauri::WebviewWindow, x: i32, y: i32, w: i32, h: i32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    };
    if let Ok(raw) = win.hwnd() {
        let hwnd = HWND(raw.0);
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

#[cfg(windows)]
fn start_tray_outside_click_watcher(app: AppHandle, open_flag: Arc<AtomicBool>) {
    use std::time::Duration;
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

    std::thread::spawn(move || {
        // Brief grace period so the opening right-click doesn't immediately dismiss the menu
        std::thread::sleep(Duration::from_millis(140));
        let mut prev_down = false;

        while open_flag.load(Ordering::SeqCst) {
            let esc = unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } < 0;
            if esc {
                hide_tray_menu(&app);
                break;
            }

            let left = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
            let right = unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } < 0;
            let any_down = left || right;

            if any_down && !prev_down {
                let mut pt = POINT::default();
                let got_pt = unsafe { GetCursorPos(&mut pt) }.is_ok();
                if got_pt {
                    if let Some(menu_win) = app.get_webview_window(TRAY_MENU_LABEL) {
                        if let Ok(raw) = menu_win.hwnd() {
                            let mut rc = RECT::default();
                            if unsafe { GetWindowRect(HWND(raw.0), &mut rc) }.is_ok() {
                                let inside = pt.x >= rc.left
                                    && pt.x <= rc.right
                                    && pt.y >= rc.top
                                    && pt.y <= rc.bottom;
                                if !inside {
                                    hide_tray_menu(&app);
                                    break;
                                }
                            }
                        }
                    } else {
                        open_flag.store(false, Ordering::SeqCst);
                        break;
                    }
                }
            }
            prev_down = any_down;
            std::thread::sleep(Duration::from_millis(25));
        }
    });
}

fn show_tray_menu_at(app: &AppHandle, pos: PhysicalPosition<f64>) {
    let menu_win = if let Some(w) = app.get_webview_window(TRAY_MENU_LABEL) {
        w
    } else {
        let built = WebviewWindowBuilder::new(
            app,
            TRAY_MENU_LABEL,
            WebviewUrl::App("tray.html".into()),
        )
        .title("Process Zen Tray")
        .inner_size(TRAY_MENU_W, TRAY_MENU_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .build();

        match built {
            Ok(w) => {
                #[cfg(windows)]
                apply_noactivate_style(&w);
                w
            }
            Err(_) => return,
        }
    };

    let scale = menu_win
        .scale_factor()
        .or_else(|_| {
            app.get_webview_window("main")
                .map(|m| m.scale_factor())
                .unwrap_or(Ok(1.0))
        })
        .unwrap_or(1.0);

    let w_px = (TRAY_MENU_W * scale).round() as i32;
    let h_px = (TRAY_MENU_H * scale).round() as i32;
    let pad = (8.0 * scale).round() as i32;

    let mut x = pos.x.round() as i32 - w_px / 2;
    let mut y = pos.y.round() as i32 - h_px - pad;

    if let Ok(Some(mon)) = menu_win.current_monitor() {
        let m_pos = mon.position();
        let m_size = mon.size();
        let min_x = m_pos.x + pad;
        let max_x = m_pos.x + m_size.width as i32 - w_px - pad;
        let min_y = m_pos.y + pad;
        let max_y = m_pos.y + m_size.height as i32 - h_px - pad;
        x = x.clamp(min_x, max_x.max(min_x));
        if y < min_y {
            y = (pos.y.round() as i32 + pad).clamp(min_y, max_y.max(min_y));
        } else {
            y = y.clamp(min_y, max_y.max(min_y));
        }
    }

    #[cfg(windows)]
    {
        apply_noactivate_style(&menu_win);
        show_window_noactivate(&menu_win, x, y, w_px, h_px);
        if let Some(state) = app.try_state::<AppState>() {
            let was_open = state.tray_menu_open.swap(true, Ordering::SeqCst);
            if !was_open {
                start_tray_outside_click_watcher(app.clone(), Arc::clone(&state.tray_menu_open));
            }
        }
    }

    #[cfg(not(windows))]
    {
        let _ = menu_win.set_position(PhysicalPosition::new(x, y));
        let _ = menu_win.show();
        let _ = menu_win.set_focus();
    }
}

#[tauri::command]
fn set_system_tray_enabled(app: AppHandle, state: State<'_, AppState>, enabled: bool) {
    state.tray_enabled.store(enabled, Ordering::Relaxed);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_visible(enabled);
    }
    if !enabled {
        hide_tray_menu(&app);
    }
}

#[tauri::command]
fn handle_close_request(app: AppHandle, state: State<'_, AppState>) {
    if state.tray_enabled.load(Ordering::Relaxed) {
        hide_tray_menu(&app);
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.hide();
        }
    } else {
        app.exit(0);
    }
}

#[tauri::command]
fn tray_open_app(app: AppHandle) {
    hide_tray_menu(&app);
    show_main_window(&app);
}

#[tauri::command]
fn tray_open_settings(app: AppHandle) {
    hide_tray_menu(&app);
    show_main_window(&app);
    let _ = app.emit("navigate-tab", "settings");
}

#[tauri::command]
fn tray_hide_menu(app: AppHandle) {
    hide_tray_menu(&app);
}

#[tauri::command]
fn tray_exit_app(app: AppHandle) {
    hide_tray_menu(&app);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_visible(false);
    }
    app.exit(0);
}

fn main() {
    #[cfg(windows)]
    let _instance_guard = match acquire_single_instance_mutex() {
        Some(h) => h,
        None => return,
    };

    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "--renderer-process-limit=1 --js-flags=--max-old-space-size=64 --disable-features=msWebOOUI,msPdfOOUI,Translate,BackForwardCache,MediaRouter,OptimizationHints --disable-background-networking --disable-component-update --disable-domain-reliability --no-pings",
        );
    }

    let tray_enabled = Arc::new(AtomicBool::new(false));
    let tray_menu_open = Arc::new(AtomicBool::new(false));
    let tray_enabled_for_close = Arc::clone(&tray_enabled);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            cpu_sampler: Arc::new(Mutex::new(CpuSampler::new())),
            icon_cache: Arc::new(Mutex::new(HashMap::new())),
            tray_enabled,
            tray_menu_open,
        })
        .setup(|app| {
            let icon = Image::from_bytes(include_bytes!("../../../assets/ZenApp.ico"))
                .ok()
                .or_else(|| app.default_window_icon().cloned());

            let mut builder = TrayIconBuilder::with_id(TRAY_ID)
                .tooltip("Process Zen - Forge")
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } => {
                        let app = tray.app_handle();
                        hide_tray_menu(app);
                        show_main_window(app);
                    }
                    TrayIconEvent::Click {
                        button: MouseButton::Right,
                        button_state: MouseButtonState::Up,
                        position,
                        ..
                    } => {
                        show_tray_menu_at(tray.app_handle(), position);
                    }
                    _ => {}
                });

            if let Some(ic) = icon {
                builder = builder.icon(ic);
            }

            let tray = builder.build(app)?;
            let _ = tray.set_visible(false);
            Ok(())
        })
        .on_window_event(move |window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    if tray_enabled_for_close.load(Ordering::Relaxed) {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_dashboard_state,
            get_process_icons,
            upsert_rule,
            remove_rule,
            set_enforce_enabled,
            set_system_tray_enabled,
            handle_close_request,
            tray_open_app,
            tray_open_settings,
            tray_hide_menu,
            tray_exit_app
        ])
        .run(tauri::generate_context!())
        .expect("error while running Process Zen - Forge");
}
