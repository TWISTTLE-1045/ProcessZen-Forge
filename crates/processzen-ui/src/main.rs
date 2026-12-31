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
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};

const TRAY_ID: &str = "main-tray";

struct AppState {
    cpu_sampler: Arc<Mutex<CpuSampler>>,
    icon_cache: Arc<Mutex<HashMap<String, String>>>,
    tray_enabled: Arc<AtomicBool>,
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

    let name: Vec<u16> = OsStr::new("Local\\ProcessZenForge_SingleInstance")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe { CreateMutexW(None, true, PCWSTR(name.as_ptr())) }.ok()?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return None;
    }
    Some(handle)
}

#[cfg(windows)]
fn signal_existing_instance() {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};

    let name: Vec<u16> = OsStr::new("Local\\ProcessZenForge_WakeEvent")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    if let Ok(ev) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) } {
        let _ = unsafe { SetEvent(ev) };
        let _ = unsafe { CloseHandle(ev) };
    }
}

#[cfg(windows)]
fn spawn_wake_listener(app: AppHandle) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};

    std::thread::spawn(move || {
        let name: Vec<u16> = OsStr::new("Local\\ProcessZenForge_WakeEvent")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let ev = match unsafe { CreateEventW(None, false, false, PCWSTR(name.as_ptr())) } {
            Ok(h) => h,
            Err(_) => return,
        };
        loop {
            let res = unsafe { WaitForSingleObject(ev, INFINITE) };
            if res != WAIT_OBJECT_0 {
                break;
            }
            let was_in_tray = app
                .get_webview_window("main")
                .and_then(|w| w.is_visible().ok())
                .map(|vis| !vis)
                .unwrap_or(false);
            show_main_window(&app);
            let _ = app.emit("second-instance-launch", was_in_tray);
        }
    });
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

#[cfg(windows)]
fn apply_native_menu_theme(mode: &str) {
    use windows::core::PCSTR;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

    // PreferredAppMode: 1 = AllowDark (Follow System), 2 = ForceDark, 3 = ForceLight
    let pref_mode: i32 = match mode {
        "dark" => 2,
        "light" => 3,
        _ => 1,
    };

    unsafe {
        if let Ok(hmod) = LoadLibraryA(PCSTR(b"uxtheme.dll\0".as_ptr())) {
            if let Some(p_set) = GetProcAddress(hmod, PCSTR(135usize as *const u8)) {
                let set_preferred_app_mode: extern "system" fn(i32) -> i32 =
                    std::mem::transmute(p_set);
                set_preferred_app_mode(pref_mode);
            }
            if let Some(p_flush) = GetProcAddress(hmod, PCSTR(136usize as *const u8)) {
                let flush_menu_themes: extern "system" fn() = std::mem::transmute(p_flush);
                flush_menu_themes();
            }
        }
    }
}

#[tauri::command]
fn set_native_theme(mode: String) {
    #[cfg(windows)]
    apply_native_menu_theme(&mode);
    #[cfg(not(windows))]
    let _ = mode;
}

#[tauri::command]
fn set_system_tray_enabled(app: AppHandle, state: State<'_, AppState>, enabled: bool) {
    state.tray_enabled.store(enabled, Ordering::Relaxed);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_visible(enabled);
    }
}

#[tauri::command]
fn handle_close_request(app: AppHandle, state: State<'_, AppState>) {
    if state.tray_enabled.load(Ordering::Relaxed) {
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.hide();
        }
    } else {
        app.exit(0);
    }
}

fn main() {
    #[cfg(windows)]
    let _instance_guard = match acquire_single_instance_mutex() {
        Some(h) => h,
        None => {
            signal_existing_instance();
            return;
        }
    };

    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "--renderer-process-limit=1 --js-flags=--max-old-space-size=64 --disable-features=msWebOOUI,msPdfOOUI,Translate,BackForwardCache,MediaRouter,OptimizationHints --disable-background-networking --disable-component-update --disable-domain-reliability --no-pings",
        );
    }

    let tray_enabled = Arc::new(AtomicBool::new(false));
    let tray_enabled_for_close = Arc::clone(&tray_enabled);

    // Ensure the user-level background engine is running (zero admin privileges required)
    #[cfg(windows)]
    {
        if !client::is_service_running() {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    let candidates = [
                        dir.join("bin").join("ZenForgeService.exe"),
                        dir.join("ZenForgeService.exe"),
                    ];
                    if let Some(svc_path) = candidates.into_iter().find(|p| p.exists()) {
                        use std::os::windows::process::CommandExt;
                        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                        let _ = std::process::Command::new(svc_path)
                            .creation_flags(CREATE_NO_WINDOW)
                            .spawn();
                    }
                }
            }
        }
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            cpu_sampler: Arc::new(Mutex::new(CpuSampler::new())),
            icon_cache: Arc::new(Mutex::new(HashMap::new())),
            tray_enabled,
        })
        .setup(|app| {
            #[cfg(windows)]
            {
                apply_native_menu_theme("dark");
                spawn_wake_listener(app.handle().clone());
            }

            let icon = Image::from_bytes(include_bytes!("../../../assets/ZenApp.ico"))
                .ok()
                .or_else(|| app.default_window_icon().cloned());

            let item_open =
                MenuItem::with_id(app, "tray_open", "Open Process Zen", true, None::<&str>)?;
            let item_settings =
                MenuItem::with_id(app, "tray_settings", "Settings", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let item_exit = MenuItem::with_id(app, "tray_exit", "Exit App", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&item_open, &item_settings, &sep, &item_exit])?;

            let mut builder = TrayIconBuilder::with_id(TRAY_ID)
                .tooltip("Process Zen - Forge")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "tray_open" => {
                        show_main_window(app);
                    }
                    "tray_settings" => {
                        show_main_window(app);
                        let _ = app.emit("navigate-tab", "settings");
                    }
                    "tray_exit" => {
                        if let Some(tray) = app.tray_by_id(TRAY_ID) {
                            let _ = tray.set_visible(false);
                        }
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
            set_native_theme,
            set_system_tray_enabled,
            handle_close_request
        ])
        .run(tauri::generate_context!())
        .expect("error while running Process Zen - Forge");
}
