use processzen_core::ipc::{IpcRequest, IpcResponse, PIPE_NAME};
use processzen_core::process::win32::{apply_to_pid, enforce_rules_once};
use processzen_core::safety::is_protected_process;
use processzen_core::{AppConfig, ConfigStore};
use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

const SERVICE_NAME: &str = "ProcessZenForgeService";

struct SharedState {
    config: Mutex<AppConfig>,
    wake_cv: Condvar,
    shutdown: AtomicBool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|a| a == "--console") {
        run_engine(None);
        return Ok(());
    }
    service_dispatcher::start(SERVICE_NAME, ffi_service_main)?;
    Ok(())
}

define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<OsString>) {
    let state = Arc::new(SharedState {
        config: Mutex::new(ConfigStore::new(ConfigStore::default_service_path()).load().unwrap_or_default()),
        wake_cv: Condvar::new(),
        shutdown: AtomicBool::new(false),
    });

    let state_for_handler = Arc::clone(&state);
    let status_handle = match service_control_handler::register(SERVICE_NAME, move |control_event| {
        match control_event {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                state_for_handler.shutdown.store(true, Ordering::SeqCst);
                state_for_handler.wake_cv.notify_all();
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    }) {
        Ok(h) => h,
        Err(_) => return,
    };

    let _ = status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    });

    run_engine(Some(state));

    let _ = status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    });
}

fn run_engine(existing_state: Option<Arc<SharedState>>) {
    let store = Arc::new(ConfigStore::new(ConfigStore::default_service_path()));
    let state = existing_state.unwrap_or_else(|| {
        Arc::new(SharedState {
            config: Mutex::new(store.load().unwrap_or_default()),
            wake_cv: Condvar::new(),
            shutdown: AtomicBool::new(false),
        })
    });

    // Spawn Named Pipe IPC server thread
    let ipc_state = Arc::clone(&state);
    let ipc_store = Arc::clone(&store);
    std::thread::spawn(move || {
        pipe_server_loop(ipc_state, ipc_store);
    });

    // Main Enforcer Loop
    while !state.shutdown.load(Ordering::SeqCst) {
        let (enabled, interval_ms, rules) = {
            let guard = state.config.lock().unwrap();
            (
                guard.enforce_enabled,
                guard.poll_interval_ms.clamp(1000, 30_000),
                guard.rules.clone(),
            )
        };

        if enabled && !rules.is_empty() {
            let _ = enforce_rules_once(&rules);
        }

        let guard = state.config.lock().unwrap();
        let _ = state
            .wake_cv
            .wait_timeout(guard, Duration::from_millis(interval_ms));
    }
}

#[cfg(windows)]
fn pipe_server_loop(state: Arc<SharedState>, store: Arc<ConfigStore>) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HLOCAL};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::{
        FlushFileBuffers, ReadFile, WriteFile, PIPE_ACCESS_DUPLEX,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    let pipe_wide: Vec<u16> = OsStr::new(PIPE_NAME)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // Allow SYSTEM + Administrators full access, and Authenticated Users (asInvoker UI) read/write.
    let sddl_wide: Vec<u16> = OsStr::new("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut sd = PSECURITY_DESCRIPTOR::default();
    let has_sd = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl_wide.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .is_ok()
    };

    let mut sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: if has_sd { sd.0 } else { std::ptr::null_mut() },
        bInheritHandle: false.into(),
    };

    while !state.shutdown.load(Ordering::SeqCst) {
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(pipe_wide.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                0,
                if has_sd { Some(&mut sa as *mut _) } else { None },
            )
        };

        if handle.is_invalid() {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }

        let connected = unsafe { ConnectNamedPipe(handle, None) }.is_ok();
        if connected || unsafe { windows::Win32::Foundation::GetLastError() } == windows::Win32::Foundation::ERROR_PIPE_CONNECTED {
            let mut buf = [0u8; 65536];
            let mut read = 0u32;
            if unsafe { ReadFile(handle, Some(&mut buf), Some(&mut read), None) }.is_ok() && read > 0 {
                let response = handle_ipc_payload(&buf[..read as usize], &state, &store);
                if let Ok(mut out) = serde_json::to_vec(&response) {
                    out.push(b'\n');
                    let mut written = 0u32;
                    let _ = unsafe { WriteFile(handle, Some(&out), Some(&mut written), None) };
                    let _ = unsafe { FlushFileBuffers(handle) };
                }
            }
            let _ = unsafe { DisconnectNamedPipe(handle) };
        }
        let _ = unsafe { CloseHandle(handle) };
    }

    if has_sd && !sd.0.is_null() {
        unsafe {
            let _ = LocalFree(HLOCAL(sd.0));
        }
    }
}

fn handle_ipc_payload(
    bytes: &[u8],
    state: &Arc<SharedState>,
    store: &Arc<ConfigStore>,
) -> IpcResponse {
    let req: IpcRequest = match serde_json::from_slice(bytes) {
        Ok(r) => r,
        Err(e) => {
            return IpcResponse::Error {
                message: format!("Invalid IPC request: {e}"),
            }
        }
    };

    match req {
        IpcRequest::Ping => IpcResponse::Pong {
            version: env!("CARGO_PKG_VERSION").to_string(),
        },
        IpcRequest::GetConfig => {
            let cfg = state.config.lock().unwrap().clone();
            IpcResponse::Config { config: cfg }
        }
        IpcRequest::SetEnforceEnabled { enabled } => {
            let mut guard = state.config.lock().unwrap();
            guard.enforce_enabled = enabled;
            if let Err(e) = store.save(&guard) {
                return IpcResponse::Error {
                    message: format!("Failed to save config: {e}"),
                };
            }
            let updated = guard.clone();
            drop(guard);
            state.wake_cv.notify_all();
            IpcResponse::Ok {
                message: if enabled {
                    "Auto-Enforce enabled".to_string()
                } else {
                    "Auto-Enforce paused".to_string()
                },
                config: Some(updated),
            }
        }
        IpcRequest::UpsertRule {
            process_name,
            affinity_mask,
            priority,
            apply_pid,
        } => {
            if is_protected_process(apply_pid, &process_name, None) {
                return IpcResponse::Error {
                    message: format!("Blocked: '{process_name}' is a protected system process"),
                };
            }

            match store.upsert_rule(&process_name, affinity_mask, priority) {
                Ok(updated) => {
                    {
                        let mut guard = state.config.lock().unwrap();
                        *guard = updated.clone();
                    }
                    let apply_note = if let Some(pid) = apply_pid {
                        match apply_to_pid(pid, &process_name, affinity_mask, priority) {
                            Ok(()) => format!("Rule saved & applied to '{process_name}'"),
                            Err(e) => format!("Rule saved for '{process_name}' (pending privilege: {e})"),
                        }
                    } else {
                        format!("Rule saved for '{process_name}'")
                    };
                    state.wake_cv.notify_all();
                    IpcResponse::Ok {
                        message: apply_note,
                        config: Some(updated),
                    }
                }
                Err(e) => IpcResponse::Error {
                    message: e.to_string(),
                },
            }
        }
        IpcRequest::RemoveRule { process_name } => match store.remove_rule(&process_name) {
            Ok(updated) => {
                let mut guard = state.config.lock().unwrap();
                *guard = updated.clone();
                drop(guard);
                IpcResponse::Ok {
                    message: format!("Removed rule for '{process_name}'"),
                    config: Some(updated),
                }
            }
            Err(e) => IpcResponse::Error {
                message: e.to_string(),
            },
        },
    }
}
