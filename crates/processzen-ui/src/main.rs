#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use processzen_core::ipc::{client, IpcRequest, IpcResponse};
use processzen_core::process::win32::{apply_to_pid, enumerate_processes, read_system_stats, CpuSampler};
use processzen_core::safety::{normalize_process_name, PriorityLevel};
use processzen_core::{AppConfig, ProcessSnapshot, SystemStats};
use serde::Serialize;
use std::sync::Mutex;
use tauri::State;

struct AppState {
    cpu_sampler: Mutex<CpuSampler>,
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
fn get_dashboard_state(state: State<'_, AppState>) -> DashboardState {
    let stats = {
        let mut sampler = state.cpu_sampler.lock().unwrap();
        read_system_stats(&mut sampler)
    };
    let processes = enumerate_processes();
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
                    message: "Service is offline — start ProcessZen Service to save rules."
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

fn main() {
    #[cfg(windows)]
    let _instance_guard = match acquire_single_instance_mutex() {
        Some(h) => h,
        None => return,
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            cpu_sampler: Mutex::new(CpuSampler::new()),
        })
        .invoke_handler(tauri::generate_handler![
            get_dashboard_state,
            upsert_rule,
            remove_rule,
            set_enforce_enabled
        ])
        .run(tauri::generate_context!())
        .expect("error while running ProcessZen Forge");
}
