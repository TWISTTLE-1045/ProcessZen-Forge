use crate::config::ProcessRule;
use crate::safety::{is_protected_process, validate_affinity_mask, PriorityLevel};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProcessError {
    #[error("Process '{0}' is protected and cannot be modified")]
    Protected(String),
    #[error("Invalid affinity mask")]
    InvalidAffinity,
    #[error("Access denied (requires LocalSystem service for elevated processes)")]
    AccessDenied,
    #[error("Win32 error: {0}")]
    Win32(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessSnapshot {
    pub pid: u32,
    pub name: String,
    pub exe_path: Option<String>,
    pub memory_mb: u64,
    pub priority: Option<PriorityLevel>,
    pub affinity_mask: Option<u64>,
    pub is_protected: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct SystemStats {
    pub cpu_percent: f32,
    pub used_ram_gb: f64,
    pub total_ram_gb: f64,
    pub logical_cores: usize,
}

#[cfg(windows)]
pub mod win32 {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, MAX_PATH};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::SystemInformation::{
        GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
    };
    use windows::Win32::System::Threading::{
        GetPriorityClass, GetProcessAffinityMask, GetSystemTimes, OpenProcess,
        QueryFullProcessImageNameW, SetPriorityClass, SetProcessAffinityMask,
        ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS,
        IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, REALTIME_PRIORITY_CLASS,
    };

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    pub struct CpuSampler {
        prev_idle: u64,
        prev_kernel: u64,
        prev_user: u64,
    }

    impl CpuSampler {
        pub fn new() -> Self {
            let mut s = Self {
                prev_idle: 0,
                prev_kernel: 0,
                prev_user: 0,
            };
            let _ = s.sample();
            s
        }

        pub fn sample(&mut self) -> f32 {
            let mut idle = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            unsafe {
                if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_err() {
                    return 0.0;
                }
            }

            let idle_u = filetime_to_u64(idle);
            let kernel_u = filetime_to_u64(kernel);
            let user_u = filetime_to_u64(user);

            let d_idle = idle_u.saturating_sub(self.prev_idle);
            let d_kernel = kernel_u.saturating_sub(self.prev_kernel);
            let d_user = user_u.saturating_sub(self.prev_user);

            self.prev_idle = idle_u;
            self.prev_kernel = kernel_u;
            self.prev_user = user_u;

            let total = d_kernel + d_user;
            if total == 0 {
                0.0
            } else {
                (((total - d_idle) as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
            }
        }
    }

    fn filetime_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    pub fn read_system_stats(sampler: &mut CpuSampler) -> SystemStats {
        let cpu_percent = sampler.sample();
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let mut sys = SYSTEM_INFO::default();
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut mem);
            GetSystemInfo(&mut sys);
        }

        let total_ram_gb = mem.ullTotalPhys as f64 / 1024.0 / 1024.0 / 1024.0;
        let avail_ram_gb = mem.ullAvailPhys as f64 / 1024.0 / 1024.0 / 1024.0;

        SystemStats {
            cpu_percent,
            used_ram_gb: (total_ram_gb - avail_ram_gb).max(0.0),
            total_ram_gb,
            logical_cores: sys.dwNumberOfProcessors.max(1) as usize,
        }
    }

    pub fn enumerate_processes() -> Vec<ProcessSnapshot> {
        let mut result = Vec::new();
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        let Ok(snap_handle) = snapshot else {
            return result;
        };
        let _guard = OwnedHandle(snap_handle);

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if unsafe { Process32FirstW(snap_handle, &mut entry) }.is_err() {
            return result;
        }

        loop {
            let pid = entry.th32ProcessID;
            let raw_name = utf16_z_to_string(&entry.szExeFile);
            let name = raw_name
                .trim_end_matches(".exe")
                .trim_end_matches(".EXE")
                .to_string();

            let (exe_path, memory_mb, priority, affinity_mask) = inspect_process(pid);
            let is_protected = is_protected_process(Some(pid), &name, exe_path.as_deref());

            result.push(ProcessSnapshot {
                pid,
                name,
                exe_path,
                memory_mb,
                priority,
                affinity_mask,
                is_protected,
            });

            if unsafe { Process32NextW(snap_handle, &mut entry) }.is_err() {
                break;
            }
        }

        result.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        result
    }

    fn inspect_process(
        pid: u32,
    ) -> (
        Option<String>,
        u64,
        Option<PriorityLevel>,
        Option<u64>,
    ) {
        if pid <= 4 {
            return (None, 0, None, None);
        }

        let Ok(handle) =
            (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return (None, 0, None, None);
        };
        let _guard = OwnedHandle(handle);

        // Executable path
        let mut buf = [0u16; MAX_PATH as usize];
        let mut size = buf.len() as u32;
        let exe_path = if unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
        }
        .is_ok()
        {
            Some(OsString::from_wide(&buf[..size as usize]).to_string_lossy().into_owned())
        } else {
            None
        };

        // Memory
        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let memory_mb = if unsafe { GetProcessMemoryInfo(handle, &mut pmc, pmc.cb) }.is_ok() {
            (pmc.WorkingSetSize / 1024 / 1024) as u64
        } else {
            0
        };

        // Priority
        let prio_raw = unsafe { GetPriorityClass(handle) };
        let priority = match prio_raw {
            x if x == IDLE_PRIORITY_CLASS.0 => Some(PriorityLevel::Idle),
            x if x == BELOW_NORMAL_PRIORITY_CLASS.0 => Some(PriorityLevel::BelowNormal),
            x if x == NORMAL_PRIORITY_CLASS.0 => Some(PriorityLevel::Normal),
            x if x == ABOVE_NORMAL_PRIORITY_CLASS.0 => Some(PriorityLevel::AboveNormal),
            x if x == HIGH_PRIORITY_CLASS.0 => Some(PriorityLevel::High),
            x if x == REALTIME_PRIORITY_CLASS.0 => Some(PriorityLevel::Realtime),
            _ => None,
        };

        // Affinity
        let mut proc_mask: usize = 0;
        let mut sys_mask: usize = 0;
        let affinity_mask =
            if unsafe { GetProcessAffinityMask(handle, &mut proc_mask, &mut sys_mask) }.is_ok() {
                Some(proc_mask as u64)
            } else {
                None
            };

        (exe_path, memory_mb, priority, affinity_mask)
    }

    pub fn apply_to_pid(
        pid: u32,
        process_name: &str,
        affinity_mask: Option<u64>,
        priority: Option<PriorityLevel>,
    ) -> Result<(), ProcessError> {
        if is_protected_process(Some(pid), process_name, None) {
            return Err(ProcessError::Protected(process_name.to_string()));
        }

        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION,
                false,
                pid,
            )
        }
        .map_err(|_| ProcessError::AccessDenied)?;
        let _guard = OwnedHandle(handle);

        // Re-check actual image path before mutating anything!
        let mut buf = [0u16; MAX_PATH as usize];
        let mut size = buf.len() as u32;
        if unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
        }
        .is_ok()
        {
            let exe = OsString::from_wide(&buf[..size as usize])
                .to_string_lossy()
                .into_owned();
            if is_protected_process(Some(pid), process_name, Some(&exe)) {
                return Err(ProcessError::Protected(process_name.to_string()));
            }
        }

        if let Some(mask) = affinity_mask {
            let mut current_mask: usize = 0;
            let mut system_mask: usize = 0;
            unsafe {
                GetProcessAffinityMask(handle, &mut current_mask, &mut system_mask)
                    .map_err(|e| ProcessError::Win32(e.to_string()))?;
            }
            let valid_mask =
                validate_affinity_mask(mask, system_mask).ok_or(ProcessError::InvalidAffinity)?;
            if current_mask != valid_mask {
                unsafe {
                    SetProcessAffinityMask(handle, valid_mask)
                        .map_err(|e| ProcessError::Win32(e.to_string()))?;
                }
            }
        }

        if let Some(prio) = priority {
            let current_prio = unsafe { GetPriorityClass(handle) };
            let target_flag = prio.to_win32_flag();
            if current_prio != target_flag.0 {
                unsafe {
                    SetPriorityClass(handle, target_flag)
                        .map_err(|e| ProcessError::Win32(e.to_string()))?;
                }
            }
        }

        Ok(())
    }

    pub fn enforce_rules_once(rules: &[ProcessRule]) -> usize {
        if rules.is_empty() {
            return 0;
        }
        let processes = enumerate_processes();
        let mut applied_count = 0;

        for rule in rules.iter().filter(|r| r.enabled) {
            if is_protected_process(None, &rule.process_name, None) {
                continue;
            }
            for proc in processes
                .iter()
                .filter(|p| !p.is_protected && p.name.eq_ignore_ascii_case(&rule.process_name))
            {
                if apply_to_pid(proc.pid, &proc.name, rule.affinity_mask, rule.priority).is_ok() {
                    applied_count += 1;
                }
            }
        }

        applied_count
    }

    fn utf16_z_to_string(slice: &[u16]) -> String {
        let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        OsString::from_wide(&slice[..len])
            .to_string_lossy()
            .into_owned()
    }
}
