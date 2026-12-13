use crate::config::{AppConfig, ProcessRule};
use crate::safety::PriorityLevel;
use serde::{Deserialize, Serialize};

pub const PIPE_NAME: &str = r"\\.\pipe\ProcessZenForgeService";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    GetConfig,
    SetEnforceEnabled {
        enabled: bool,
    },
    UpsertRule {
        process_name: String,
        affinity_mask: Option<u64>,
        priority: Option<PriorityLevel>,
        apply_pid: Option<u32>,
    },
    RemoveRule {
        process_name: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Pong {
        version: String,
    },
    Config {
        config: AppConfig,
    },
    Ok {
        message: String,
        config: Option<AppConfig>,
    },
    Error {
        message: String,
    },
}

#[cfg(windows)]
pub mod client {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE,
        OPEN_EXISTING,
    };

    pub fn send_request(req: &IpcRequest) -> Result<IpcResponse, String> {
        let wide: Vec<u16> = OsStr::new(PIPE_NAME)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                HANDLE::default(),
            )
        }
        .map_err(|e| format!("Service offline or unreachable: {e}"))?;

        struct Guard(HANDLE);
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
        let _guard = Guard(handle);

        let mut payload = serde_json::to_vec(req).map_err(|e| e.to_string())?;
        payload.push(b'\n');

        let mut written = 0u32;
        unsafe {
            WriteFile(handle, Some(&payload), Some(&mut written), None)
                .map_err(|e| format!("Pipe write failed: {e}"))?;
        }

        let mut buf = [0u8; 65536];
        let mut read = 0u32;
        unsafe {
            ReadFile(handle, Some(&mut buf), Some(&mut read), None)
                .map_err(|e| format!("Pipe read failed: {e}"))?;
        }

        let response: IpcResponse =
            serde_json::from_slice(&buf[..read as usize]).map_err(|e| e.to_string())?;
        Ok(response)
    }

    pub fn is_service_running() -> bool {
        matches!(send_request(&IpcRequest::Ping), Ok(IpcResponse::Pong { .. }))
    }

    pub fn fetch_rules_fallback(cfg: &AppConfig) -> Vec<ProcessRule> {
        cfg.rules.clone()
    }
}
