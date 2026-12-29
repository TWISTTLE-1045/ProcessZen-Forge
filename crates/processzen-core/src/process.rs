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
    pub can_modify: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiskStat {
    pub id: String,
    pub title: String,
    pub drive_letter: String,
    pub label: String,
    pub model: String,
    pub disk_type: String,
    pub total_gb: f64,
    pub free_gb: f64,
    pub active_percent: f32,
    pub avg_response_ms: f64,
    pub read_kbps: f64,
    pub write_kbps: f64,
    pub is_system_disk: bool,
    pub has_page_file: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetworkStat {
    pub id: String,
    pub title: String,
    pub adapter_name: String,
    pub conn_type: String,
    pub ipv4: String,
    pub ipv6: String,
    pub send_mbps: f64,
    pub recv_mbps: f64,
    pub link_mbps: f64,
    pub utilization_percent: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpuStat {
    pub id: String,
    pub title: String,
    pub name: String,
    pub vram_gb: f64,
    pub dedicated_used_gb: f64,
    pub shared_vram_gb: f64,
    pub shared_used_gb: f64,
    pub utilization_percent: f32,
    pub temp_c: Option<u32>,
    pub driver_version: String,
    pub driver_date: String,
    pub directx_version: String,
    pub physical_location: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemStats {
    pub cpu_percent: f32,
    pub cpu_name: String,
    pub cpu_ghz: f32,
    pub cpu_current_ghz: f32,
    pub cpu_temp_c: Option<u32>,
    pub sockets: usize,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub virtualization_enabled: bool,
    pub l1_cache_kb: u64,
    pub l2_cache_mb: f64,
    pub l3_cache_mb: f64,
    pub processes_count: u32,
    pub threads_count: u32,
    pub handles_count: u32,
    pub used_ram_gb: f64,
    pub total_ram_gb: f64,
    pub mem_installed_gb: f64,
    pub mem_type: String,
    pub mem_speed_mts: u32,
    pub mem_slots_used: u32,
    pub mem_slots_total: u32,
    pub mem_form_factor: String,
    pub mem_hw_reserved_mb: u64,
    pub commit_used_gb: f64,
    pub commit_limit_gb: f64,
    pub mem_cached_gb: f64,
    pub mem_paged_pool_mb: f64,
    pub mem_nonpaged_pool_mb: f64,
    pub uptime_secs: u64,
    pub disks: Vec<DiskStat>,
    pub networks: Vec<NetworkStat>,
    pub gpus: Vec<GpuStat>,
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

    struct DriveSampleInfo {
        letter: String,
        label: String,
        model: String,
        disk_type: String,
        total_gb: f64,
        free_gb: f64,
        is_system_disk: bool,
        has_page_file: bool,
        active_counter: isize,
        resp_counter: isize,
        read_counter: isize,
        write_counter: isize,
    }

    struct MemHardwareInfo {
        installed_kb: u64,
        installed_gb: f64,
        mem_type: String,
        speed_mts: u32,
        slots_used: u32,
        slots_total: u32,
        form_factor: String,
    }

    struct CpuTopology {
        sockets: usize,
        physical_cores: usize,
        l1_cache_kb: u64,
        l2_cache_mb: f64,
        l3_cache_mb: f64,
        virtualization_enabled: bool,
    }

    pub struct CpuSampler {
        prev_idle: u64,
        prev_kernel: u64,
        prev_user: u64,
        cpu_name: String,
        cpu_ghz: f32,
        topo: CpuTopology,
        mem_hw: MemHardwareInfo,
        gpus: Vec<GpuStat>,
        gpu_counters: Vec<isize>,
        cpu_temp_counter: isize,
        drives: Vec<DriveSampleInfo>,
        pdh_query: isize,
        net_prev: std::collections::HashMap<u64, (u64, u64)>,
        net_prev_time: std::time::Instant,
    }

    impl Drop for CpuSampler {
        fn drop(&mut self) {
            if self.pdh_query != 0 {
                unsafe {
                    let _ = windows::Win32::System::Performance::PdhCloseQuery(self.pdh_query);
                }
            }
        }
    }

    impl CpuSampler {
        pub fn new() -> Self {
            let (cpu_name, cpu_ghz) = read_cpu_registry_info();
            let topo = read_cpu_topology();
            let mem_hw = read_smbios_memory_info();
            let (gpus, gpu_luids) = read_all_gpus();
            let (pdh_query, drives, gpu_counters, cpu_temp_counter) = init_pdh_and_drives(&gpu_luids);
            let mut s = Self {
                prev_idle: 0,
                prev_kernel: 0,
                prev_user: 0,
                cpu_name,
                cpu_ghz,
                topo,
                mem_hw,
                gpus,
                gpu_counters,
                cpu_temp_counter,
                drives,
                pdh_query,
                net_prev: std::collections::HashMap::new(),
                net_prev_time: std::time::Instant::now(),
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
        if sampler.pdh_query != 0 {
            unsafe {
                let _ = windows::Win32::System::Performance::PdhCollectQueryData(sampler.pdh_query);
            }
        }

        let disks: Vec<DiskStat> = sampler
            .drives
            .iter()
            .enumerate()
            .map(|(idx, d)| {
                let active_percent = read_pdh_counter(d.active_counter).clamp(0.0, 100.0) as f32;
                let avg_response_ms = (read_pdh_counter(d.resp_counter) * 1000.0).max(0.0);
                let read_kbps = (read_pdh_counter(d.read_counter) / 1024.0).max(0.0);
                let write_kbps = (read_pdh_counter(d.write_counter) / 1024.0).max(0.0);
                DiskStat {
                    id: format!("disk_{idx}"),
                    title: format!("Disk {idx} ({}:)", d.letter),
                    drive_letter: d.letter.clone(),
                    label: d.label.clone(),
                    model: d.model.clone(),
                    disk_type: d.disk_type.clone(),
                    total_gb: d.total_gb,
                    free_gb: d.free_gb,
                    active_percent,
                    avg_response_ms,
                    read_kbps,
                    write_kbps,
                    is_system_disk: d.is_system_disk,
                    has_page_file: d.has_page_file,
                }
            })
            .collect();

        let nv_temp = read_nvidia_gpu_temp();
        let mut gpus: Vec<GpuStat> = sampler
            .gpus
            .iter()
            .enumerate()
            .map(|(idx, g)| {
                let mut cloned = g.clone();
                let counter = sampler.gpu_counters.get(idx).copied().unwrap_or(0);
                cloned.utilization_percent = read_pdh_counter(counter).clamp(0.0, 100.0) as f32;
                if cloned.name.to_ascii_lowercase().contains("nvidia") {
                    cloned.temp_c = nv_temp;
                }
                cloned
            })
            .collect();
        sample_gpu_memory(&mut gpus);

        let networks = sample_networks(&mut sampler.net_prev, &mut sampler.net_prev_time);

        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let mut sys = SYSTEM_INFO::default();
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut mem);
            GetSystemInfo(&mut sys);
        }

        let logical_cores = sys.dwNumberOfProcessors.max(1) as usize;
        let cpu_current_ghz = read_live_cpu_ghz(logical_cores, sampler.cpu_ghz);
        let (processes_count, threads_count, handles_count, mem_cached_gb, mem_paged_pool_mb, mem_nonpaged_pool_mb) =
            read_performance_info();

        let total_ram_gb = mem.ullTotalPhys as f64 / 1024.0 / 1024.0 / 1024.0;
        let avail_ram_gb = mem.ullAvailPhys as f64 / 1024.0 / 1024.0 / 1024.0;
        let commit_limit_gb = mem.ullTotalPageFile as f64 / 1024.0 / 1024.0 / 1024.0;
        let commit_avail_gb = mem.ullAvailPageFile as f64 / 1024.0 / 1024.0 / 1024.0;
        let uptime_secs = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() / 1000 };

        let raw_tz = read_pdh_counter(sampler.cpu_temp_counter);
        let cpu_temp_c = if raw_tz > 2000.0 && raw_tz < 4500.0 {
            Some(((raw_tz / 10.0) - 273.15).round() as u32)
        } else if raw_tz > 200.0 && raw_tz < 450.0 {
            Some((raw_tz - 273.15).round() as u32)
        } else {
            None
        };

        SystemStats {
            cpu_percent,
            cpu_name: sampler.cpu_name.clone(),
            cpu_ghz: sampler.cpu_ghz,
            cpu_current_ghz,
            cpu_temp_c,
            sockets: sampler.topo.sockets.max(1),
            physical_cores: sampler.topo.physical_cores.max(1),
            logical_cores,
            virtualization_enabled: sampler.topo.virtualization_enabled,
            l1_cache_kb: sampler.topo.l1_cache_kb,
            l2_cache_mb: sampler.topo.l2_cache_mb,
            l3_cache_mb: sampler.topo.l3_cache_mb,
            processes_count,
            threads_count,
            handles_count,
            used_ram_gb: (total_ram_gb - avail_ram_gb).max(0.0),
            total_ram_gb,
            mem_installed_gb: if sampler.mem_hw.installed_gb > 0.0 {
                sampler.mem_hw.installed_gb
            } else {
                total_ram_gb
            },
            mem_type: sampler.mem_hw.mem_type.clone(),
            mem_speed_mts: sampler.mem_hw.speed_mts,
            mem_slots_used: sampler.mem_hw.slots_used,
            mem_slots_total: sampler.mem_hw.slots_total,
            mem_form_factor: sampler.mem_hw.form_factor.clone(),
            mem_hw_reserved_mb: (sampler.mem_hw.installed_kb * 1024)
                .saturating_sub(mem.ullTotalPhys)
                / (1024 * 1024),
            commit_used_gb: (commit_limit_gb - commit_avail_gb).max(0.0),
            commit_limit_gb,
            mem_cached_gb,
            mem_paged_pool_mb,
            mem_nonpaged_pool_mb,
            uptime_secs,
            disks,
            networks,
            gpus,
        }
    }

    fn read_cpu_registry_info() -> (String, f32) {
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
            REG_VALUE_TYPE,
        };

        let subkey: Vec<u16> = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0\0"
            .encode_utf16()
            .collect();
        let mut hkey = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey) }.is_err() {
            return ("Processor".to_string(), 0.0);
        }

        let name_val: Vec<u16> = "ProcessorNameString\0".encode_utf16().collect();
        let mut name_buf = [0u16; 128];
        let mut name_bytes = (name_buf.len() * 2) as u32;
        let mut val_type = REG_VALUE_TYPE::default();
        let cpu_name = if unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(name_val.as_ptr()),
                None,
                Some(&mut val_type),
                Some(name_buf.as_mut_ptr() as *mut u8),
                Some(&mut name_bytes),
            )
        }
        .is_ok()
        {
            let len = (name_bytes as usize / 2).min(name_buf.len());
            String::from_utf16_lossy(&name_buf[..len])
                .trim_end_matches('\0')
                .trim()
                .to_string()
        } else {
            "Processor".to_string()
        };

        let mhz_val: Vec<u16> = "~MHz\0".encode_utf16().collect();
        let mut mhz: u32 = 0;
        let mut mhz_bytes = std::mem::size_of::<u32>() as u32;
        let cpu_ghz = if unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(mhz_val.as_ptr()),
                None,
                Some(&mut val_type),
                Some(&mut mhz as *mut u32 as *mut u8),
                Some(&mut mhz_bytes),
            )
        }
        .is_ok()
        {
            mhz as f32 / 1000.0
        } else {
            0.0
        };

        unsafe {
            let _ = RegCloseKey(hkey);
        }
        (cpu_name, cpu_ghz)
    }

    fn parse_pci_location(raw: &str) -> String {
        if let Some(paren_start) = raw.rfind('(') {
            if let Some(paren_end) = raw[paren_start..].find(')') {
                let coords: Vec<&str> = raw[paren_start + 1..paren_start + paren_end]
                    .split(',')
                    .map(|s| s.trim())
                    .collect();
                if coords.len() == 3 {
                    return format!(
                        "PCI bus {}, device {}, function {}",
                        coords[0], coords[1], coords[2]
                    );
                }
            }
        }
        raw.to_string()
    }

    fn read_pci_location_for_driver(driver_key: &str) -> String {
        use windows::core::{PCWSTR, PWSTR};
        use windows::Win32::System::Registry::{
            RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY,
            HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE,
        };

        let read_str = |hkey: HKEY, val_name: &str| -> String {
            let wide_name: Vec<u16> = val_name.encode_utf16().chain(Some(0)).collect();
            let mut buf = [0u16; 256];
            let mut bytes = (buf.len() * 2) as u32;
            let mut ty = REG_VALUE_TYPE::default();
            if unsafe {
                RegQueryValueExW(
                    hkey,
                    PCWSTR(wide_name.as_ptr()),
                    None,
                    Some(&mut ty),
                    Some(buf.as_mut_ptr() as *mut u8),
                    Some(&mut bytes),
                )
            }
            .is_ok()
            {
                let len = (bytes as usize / 2).min(buf.len());
                String::from_utf16_lossy(&buf[..len])
                    .trim_end_matches('\0')
                    .trim()
                    .to_string()
            } else {
                String::new()
            }
        };

        let pci_root: Vec<u16> = "SYSTEM\\CurrentControlSet\\Enum\\PCI\0".encode_utf16().collect();
        let mut h_pci = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(pci_root.as_ptr()), 0, KEY_READ, &mut h_pci) }.is_err() {
            return String::new();
        }

        let mut result = String::new();
        let mut idx1 = 0u32;
        loop {
            let mut name1 = [0u16; 128];
            let mut len1 = name1.len() as u32;
            if unsafe { RegEnumKeyExW(h_pci, idx1, PWSTR(name1.as_mut_ptr()), &mut len1, None, PWSTR::null(), None, None) }.is_err() {
                break;
            }
            idx1 += 1;
            let sub1 = String::from_utf16_lossy(&name1[..len1 as usize]);
            let path1: Vec<u16> = format!("SYSTEM\\CurrentControlSet\\Enum\\PCI\\{sub1}\0")
                .encode_utf16()
                .collect();
            let mut h_dev = HKEY::default();
            if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(path1.as_ptr()), 0, KEY_READ, &mut h_dev) }.is_err() {
                continue;
            }
            let mut idx2 = 0u32;
            loop {
                let mut name2 = [0u16; 128];
                let mut len2 = name2.len() as u32;
                if unsafe { RegEnumKeyExW(h_dev, idx2, PWSTR(name2.as_mut_ptr()), &mut len2, None, PWSTR::null(), None, None) }.is_err() {
                    break;
                }
                idx2 += 1;
                let sub2 = String::from_utf16_lossy(&name2[..len2 as usize]);
                let path2: Vec<u16> = format!("SYSTEM\\CurrentControlSet\\Enum\\PCI\\{sub1}\\{sub2}\0")
                    .encode_utf16()
                    .collect();
                let mut h_inst = HKEY::default();
                if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(path2.as_ptr()), 0, KEY_READ, &mut h_inst) }.is_err() {
                    continue;
                }
                let drv = read_str(h_inst, "Driver");
                if drv.eq_ignore_ascii_case(driver_key) {
                    let loc = read_str(h_inst, "LocationInformation");
                    if !loc.is_empty() {
                        result = parse_pci_location(&loc);
                    }
                    unsafe {
                        let _ = RegCloseKey(h_inst);
                    }
                    break;
                }
                unsafe {
                    let _ = RegCloseKey(h_inst);
                }
            }
            unsafe {
                let _ = RegCloseKey(h_dev);
            }
            if !result.is_empty() {
                break;
            }
        }
        unsafe {
            let _ = RegCloseKey(h_pci);
        }
        result
    }

    fn read_gpu_driver_info(gpu_name: &str) -> (String, String, String, u32) {
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
            REG_VALUE_TYPE,
        };

        let read_str = |hkey: HKEY, val_name: &str| -> String {
            let wide_name: Vec<u16> = val_name.encode_utf16().chain(Some(0)).collect();
            let mut buf = [0u16; 128];
            let mut bytes = (buf.len() * 2) as u32;
            let mut ty = REG_VALUE_TYPE::default();
            if unsafe {
                RegQueryValueExW(
                    hkey,
                    PCWSTR(wide_name.as_ptr()),
                    None,
                    Some(&mut ty),
                    Some(buf.as_mut_ptr() as *mut u8),
                    Some(&mut bytes),
                )
            }
            .is_ok()
            {
                let len = (bytes as usize / 2).min(buf.len());
                String::from_utf16_lossy(&buf[..len])
                    .trim_end_matches('\0')
                    .trim()
                    .to_string()
            } else {
                String::new()
            }
        };

        let target = gpu_name.to_ascii_lowercase();
        for i in 0..16u32 {
            let driver_key = format!("{{4d36e968-e325-11ce-bfc1-08002be10318}}\\{:04}", i);
            let subkey: Vec<u16> = format!(
                "SYSTEM\\CurrentControlSet\\Control\\Class\\{driver_key}\0",
            )
            .encode_utf16()
            .collect();
            let mut hkey = HKEY::default();
            if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey) }.is_err() {
                continue;
            }
            let desc = read_str(hkey, "DriverDesc").to_ascii_lowercase();
            if !desc.is_empty() && (desc == target || desc.contains(&target) || target.contains(&desc)) {
                let ver = read_str(hkey, "DriverVersion");
                let date = read_str(hkey, "DriverDate").replace('-', "/");
                unsafe {
                    let _ = RegCloseKey(hkey);
                }
                let loc = read_pci_location_for_driver(&driver_key);
                return (ver, date, loc, i);
            }
            unsafe {
                let _ = RegCloseKey(hkey);
            }
        }
        (String::new(), String::new(), String::new(), u32::MAX)
    }

    fn read_gpu_directx_version(adapter: &windows::Win32::Graphics::Dxgi::IDXGIAdapter1) -> String {
        use std::ffi::c_void;
        use windows::core::{Interface, PCSTR};
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

        type FnD3D11CreateDevice = unsafe extern "system" fn(
            adapter: *mut c_void,
            driver_type: i32,
            software: isize,
            flags: u32,
            feature_levels: *const u32,
            num_levels: u32,
            sdk_version: u32,
            device: *mut c_void,
            feature_level: *mut u32,
            context: *mut c_void,
        ) -> i32;

        unsafe {
            let Ok(dll) = LoadLibraryA(PCSTR(b"d3d11.dll\0".as_ptr())) else {
                return "12".to_string();
            };
            let Some(proc_addr) = GetProcAddress(dll, PCSTR(b"D3D11CreateDevice\0".as_ptr())) else {
                return "12".to_string();
            };
            let create_fn: FnD3D11CreateDevice = std::mem::transmute(proc_addr);
            let levels: [u32; 4] = [0xc100, 0xc000, 0xb100, 0xb000];
            let mut out_fl = 0u32;
            let hr = create_fn(
                adapter.as_raw(),
                0,
                0,
                0,
                levels.as_ptr(),
                levels.len() as u32,
                7,
                std::ptr::null_mut(),
                &mut out_fl,
                std::ptr::null_mut(),
            );
            if hr >= 0 {
                match out_fl {
                    0xc100 => "12 (FL 12.1)".to_string(),
                    0xc000 => "12 (FL 12.0)".to_string(),
                    0xb100 => "11 (FL 11.1)".to_string(),
                    0xb000 => "11 (FL 11.0)".to_string(),
                    _ => "12".to_string(),
                }
            } else {
                "12".to_string()
            }
        }
    }

    fn read_all_gpus() -> (Vec<GpuStat>, Vec<windows::Win32::Foundation::LUID>) {
        use windows::Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
        };
        let mut items: Vec<(u32, GpuStat, windows::Win32::Foundation::LUID)> = Vec::new();
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return (Vec::new(), Vec::new());
        };
        let mut idx = 0u32;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(idx) } {
            if let Ok(desc) = unsafe { adapter.GetDesc1() } {
                let is_sw = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0;
                let name = String::from_utf16_lossy(&desc.Description)
                    .trim_end_matches('\0')
                    .trim()
                    .to_string();
                if !is_sw
                    && !name.is_empty()
                    && !name.to_ascii_lowercase().contains("microsoft basic render")
                {
                    let vram_gb = desc.DedicatedVideoMemory as f64 / 1024.0 / 1024.0 / 1024.0;
                    let shared_vram_gb = desc.SharedSystemMemory as f64 / 1024.0 / 1024.0 / 1024.0;
                    let (driver_version, driver_date, physical_location, reg_idx) =
                        read_gpu_driver_info(&name);
                    let directx_version = read_gpu_directx_version(&adapter);
                    items.push((
                        reg_idx,
                        GpuStat {
                            id: String::new(),
                            title: String::new(),
                            name,
                            vram_gb,
                            dedicated_used_gb: 0.0,
                            shared_vram_gb,
                            shared_used_gb: 0.0,
                            utilization_percent: 0.0,
                            temp_c: None,
                            driver_version,
                            driver_date,
                            directx_version,
                            physical_location,
                        },
                        desc.AdapterLuid,
                    ));
                }
            }
            idx += 1;
        }
        items.sort_by_key(|(reg_idx, _, _)| *reg_idx);
        let mut gpus = Vec::with_capacity(items.len());
        let mut luids = Vec::with_capacity(items.len());
        for (g_idx, (_, mut stat, luid)) in items.into_iter().enumerate() {
            stat.id = format!("gpu_{g_idx}");
            stat.title = format!("GPU {g_idx}");
            gpus.push(stat);
            luids.push(luid);
        }
        (gpus, luids)
    }

    fn read_d3dkmt_gpu_temp(luid: windows::Win32::Foundation::LUID) -> Option<u32> {
        use std::ffi::c_void;
        use windows::core::PCSTR;
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};

        #[repr(C)]
        struct OpenAdapterFromLuid {
            adapter_luid: windows::Win32::Foundation::LUID,
            h_adapter: u32,
        }
        #[repr(C)]
        struct CloseAdapter {
            h_adapter: u32,
        }
        #[repr(C)]
        struct QueryAdapterInfo {
            h_adapter: u32,
            query_type: u32,
            private_data: *mut c_void,
            private_data_size: u32,
        }
        #[repr(C)]
        #[derive(Default)]
        struct AdapterPerfData {
            physical_adapter_index: u32,
            memory_frequency: u64,
            max_memory_frequency: u64,
            max_memory_frequency_oc: u64,
            memory_bandwidth: u64,
            pcie_bandwidth: u64,
            fan_rpm: u32,
            power: u32,
            temperature: u32,
            power_state_override: u8,
        }

        type FnOpen = unsafe extern "system" fn(*mut OpenAdapterFromLuid) -> i32;
        type FnQuery = unsafe extern "system" fn(*const QueryAdapterInfo) -> i32;
        type FnClose = unsafe extern "system" fn(*const CloseAdapter) -> i32;

        unsafe {
            let gdi = LoadLibraryA(PCSTR(b"gdi32.dll\0".as_ptr())).ok()?;
            let open_fn: FnOpen = std::mem::transmute(GetProcAddress(
                gdi,
                PCSTR(b"D3DKMTOpenAdapterFromLuid\0".as_ptr()),
            )?);
            let query_fn: FnQuery = std::mem::transmute(GetProcAddress(
                gdi,
                PCSTR(b"D3DKMTQueryAdapterInfo\0".as_ptr()),
            )?);
            let close_fn: FnClose = std::mem::transmute(GetProcAddress(
                gdi,
                PCSTR(b"D3DKMTCloseAdapter\0".as_ptr()),
            )?);

            let mut open_args = OpenAdapterFromLuid {
                adapter_luid: luid,
                h_adapter: 0,
            };
            if open_fn(&mut open_args) != 0 || open_args.h_adapter == 0 {
                return None;
            }

            let mut perf = AdapterPerfData::default();
            let q_args = QueryAdapterInfo {
                h_adapter: open_args.h_adapter,
                query_type: 62, // KMTQAITYPE_ADAPTERPERFDATA
                private_data: (&mut perf as *mut AdapterPerfData).cast(),
                private_data_size: std::mem::size_of::<AdapterPerfData>() as u32,
            };
            let status = query_fn(&q_args);
            let close_args = CloseAdapter {
                h_adapter: open_args.h_adapter,
            };
            let _ = close_fn(&close_args);

            if status == 0 && perf.temperature > 0 && perf.temperature < 1500 {
                Some(perf.temperature / 10)
            } else {
                None
            }
        }
    }

    fn sample_gpu_memory(gpus: &mut [GpuStat]) {
        use windows::core::Interface;
        use windows::Win32::Graphics::Dxgi::{
            CreateDXGIFactory1, IDXGIAdapter3, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
            DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
            DXGI_QUERY_VIDEO_MEMORY_INFO,
        };
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
            return;
        };
        let mut idx = 0u32;
        while let Ok(adapter) = unsafe { factory.EnumAdapters1(idx) } {
            if let Ok(desc) = unsafe { adapter.GetDesc1() } {
                let is_sw = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0;
                let name = String::from_utf16_lossy(&desc.Description)
                    .trim_end_matches('\0')
                    .trim()
                    .to_string();
                if !is_sw
                    && !name.is_empty()
                    && !name.to_ascii_lowercase().contains("microsoft basic render")
                {
                    if let Some(gpu) = gpus.iter_mut().find(|g| g.name == name) {
                        if gpu.temp_c.is_none() {
                            gpu.temp_c = read_d3dkmt_gpu_temp(desc.AdapterLuid);
                        }
                        if let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() {
                            let mut local_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                            if unsafe {
                                adapter3.QueryVideoMemoryInfo(
                                    0,
                                    DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
                                    &mut local_info,
                                )
                            }
                            .is_ok()
                            {
                                gpu.dedicated_used_gb =
                                    local_info.CurrentUsage as f64 / 1024.0 / 1024.0 / 1024.0;
                            }
                            let mut non_local_info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
                            if unsafe {
                                adapter3.QueryVideoMemoryInfo(
                                    0,
                                    DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL,
                                    &mut non_local_info,
                                )
                            }
                            .is_ok()
                            {
                                gpu.shared_used_gb =
                                    non_local_info.CurrentUsage as f64 / 1024.0 / 1024.0 / 1024.0;
                            }
                        }
                    }
                }
            }
            idx += 1;
        }
    }

    fn read_smbios_memory_info() -> MemHardwareInfo {
        use windows::Win32::System::SystemInformation::{
            GetPhysicallyInstalledSystemMemory, GetSystemFirmwareTable,
            FIRMWARE_TABLE_PROVIDER,
        };

        let mut installed_kb = 0u64;
        let _ = unsafe { GetPhysicallyInstalledSystemMemory(&mut installed_kb) };
        let installed_gb = installed_kb as f64 / 1024.0 / 1024.0;

        let mut info = MemHardwareInfo {
            installed_kb,
            installed_gb,
            mem_type: String::new(),
            speed_mts: 0,
            slots_used: 0,
            slots_total: 0,
            form_factor: String::new(),
        };

        let provider = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
        let needed = unsafe { GetSystemFirmwareTable(provider, 0, None) } as usize;
        if needed <= 8 || needed > 1024 * 1024 {
            return info;
        }
        let mut buf = vec![0u8; needed];
        let written = unsafe { GetSystemFirmwareTable(provider, 0, Some(&mut buf)) } as usize;
        if written <= 8 {
            return info;
        }

        let mut pos = 8usize;
        while pos + 4 <= written {
            let stype = buf[pos];
            let slen = buf[pos + 1] as usize;
            if slen < 4 || pos + slen > written {
                break;
            }
            if stype == 17 && slen >= 0x15 {
                info.slots_total += 1;
                let size_field = u16::from_le_bytes([buf[pos + 0x0C], buf[pos + 0x0D]]);
                if size_field != 0 && size_field != 0xFFFF {
                    info.slots_used += 1;
                    if info.form_factor.is_empty() {
                        info.form_factor = match buf[pos + 0x0E] {
                            0x09 => "DIMM".to_string(),
                            0x0D => "SODIMM".to_string(),
                            0x0F => "FB-DIMM".to_string(),
                            _ => String::new(),
                        };
                    }
                    if info.mem_type.is_empty() {
                        info.mem_type = match buf[pos + 0x12] {
                            0x18 => "DDR3".to_string(),
                            0x1A => "DDR4".to_string(),
                            0x1E => "LPDDR4".to_string(),
                            0x22 => "DDR5".to_string(),
                            0x23 => "LPDDR5".to_string(),
                            _ => String::new(),
                        };
                    }
                    if info.speed_mts == 0 {
                        let conf_speed = if slen >= 0x56 {
                            u16::from_le_bytes([buf[pos + 0x54], buf[pos + 0x55]])
                        } else {
                            0
                        };
                        let max_speed = if slen >= 0x17 {
                            u16::from_le_bytes([buf[pos + 0x15], buf[pos + 0x16]])
                        } else {
                            0
                        };
                        let spd = if conf_speed > 0 && conf_speed != 0xFFFF {
                            conf_speed
                        } else if max_speed != 0xFFFF {
                            max_speed
                        } else {
                            0
                        };
                        info.speed_mts = u32::from(spd);
                    }
                }
            }
            let mut next = pos + slen;
            while next + 1 < written {
                if buf[next] == 0 && buf[next + 1] == 0 {
                    next += 2;
                    break;
                }
                next += 1;
            }
            if next <= pos + slen {
                break;
            }
            pos = next;
        }
        info
    }

    fn read_pagefile_drives() -> Vec<char> {
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
            REG_VALUE_TYPE,
        };
        let mut letters = Vec::new();
        let subkey: Vec<u16> =
            "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Memory Management\0"
                .encode_utf16()
                .collect();
        let mut hkey = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey) }.is_err() {
            return letters;
        }
        let val_name: Vec<u16> = "ExistingPageFiles\0".encode_utf16().collect();
        let mut buf = [0u16; 512];
        let mut bytes = (buf.len() * 2) as u32;
        let mut ty = REG_VALUE_TYPE::default();
        if unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut bytes),
            )
        }
        .is_ok()
        {
            let text = String::from_utf16_lossy(&buf[..(bytes as usize / 2).min(buf.len())]);
            for entry in text.split('\0') {
                let trimmed = entry.trim();
                if let Some(pos) = trimmed.find(":\\") {
                    if pos > 0 {
                        if let Some(ch) = trimmed[..pos].chars().last() {
                            letters.push(ch.to_ascii_uppercase());
                        }
                    }
                }
            }
        }
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        letters
    }

    fn read_drive_hardware_info(letter: &str) -> (String, String) {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
            OPEN_EXISTING,
        };
        use windows::Win32::System::IO::DeviceIoControl;

        #[repr(C)]
        struct StoragePropertyQuery {
            property_id: u32,
            query_type: u32,
            additional_parameters: [u8; 4],
        }

        const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D1400;
        let path: Vec<u16> = format!("\\\\.\\{letter}:\0").encode_utf16().collect();
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        };
        let Ok(h) = handle else {
            return (String::new(), "SSD".to_string());
        };
        let _guard = OwnedHandle(h);

        let mut model = String::new();
        let mut bus_type = 0u32;
        let query = StoragePropertyQuery {
            property_id: 0,
            query_type: 0,
            additional_parameters: [0; 4],
        };
        let mut out_buf = [0u8; 512];
        let mut returned = 0u32;
        if unsafe {
            DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&query as *const _ as *const _),
                std::mem::size_of::<StoragePropertyQuery>() as u32,
                Some(out_buf.as_mut_ptr() as *mut _),
                out_buf.len() as u32,
                Some(&mut returned),
                None,
            )
        }
        .is_ok()
            && returned >= 32
        {
            let read_cstr = |off: usize| -> String {
                if off == 0 || off >= out_buf.len() {
                    return String::new();
                }
                let end = out_buf[off..]
                    .iter()
                    .position(|&b| b == 0)
                    .map(|p| off + p)
                    .unwrap_or(out_buf.len());
                String::from_utf8_lossy(&out_buf[off..end]).trim().to_string()
            };
            let vendor_off = u32::from_le_bytes([out_buf[12], out_buf[13], out_buf[14], out_buf[15]]) as usize;
            let prod_off = u32::from_le_bytes([out_buf[16], out_buf[17], out_buf[18], out_buf[19]]) as usize;
            bus_type = u32::from_le_bytes([out_buf[28], out_buf[29], out_buf[30], out_buf[31]]);
            let vendor = read_cstr(vendor_off);
            let prod = read_cstr(prod_off);
            model = if vendor.is_empty() {
                prod
            } else if prod.is_empty() || prod.to_ascii_lowercase().contains(&vendor.to_ascii_lowercase()) {
                prod
            } else {
                format!("{vendor} {prod}")
            };
        }

        let mut no_seek = true;
        let seek_query = StoragePropertyQuery {
            property_id: 7,
            query_type: 0,
            additional_parameters: [0; 4],
        };
        let mut seek_buf = [0u8; 16];
        let mut seek_ret = 0u32;
        if unsafe {
            DeviceIoControl(
                h,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&seek_query as *const _ as *const _),
                std::mem::size_of::<StoragePropertyQuery>() as u32,
                Some(seek_buf.as_mut_ptr() as *mut _),
                seek_buf.len() as u32,
                Some(&mut seek_ret),
                None,
            )
        }
        .is_ok()
            && seek_ret >= 12
        {
            no_seek = seek_buf[8] == 0;
        }

        let disk_type = if bus_type == 17 {
            "SSD (NVMe)".to_string()
        } else if bus_type == 7 {
            "USB".to_string()
        } else if no_seek {
            "SSD".to_string()
        } else {
            "HDD".to_string()
        };
        (model, disk_type)
    }

    fn init_pdh_and_drives(
        gpu_luids: &[windows::Win32::Foundation::LUID],
    ) -> (isize, Vec<DriveSampleInfo>, Vec<isize>, isize) {
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
        };
        use windows::Win32::System::Performance::{
            PdhAddEnglishCounterW, PdhCollectQueryData, PdhOpenQueryW,
        };

        let mut query: isize = 0;
        let has_query = unsafe { PdhOpenQueryW(None, 0, &mut query) } == 0;
        let sys_drive = std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".to_string())
            .chars()
            .next()
            .unwrap_or('C')
            .to_ascii_uppercase();

        let add_counter = |path: String| -> isize {
            if !has_query {
                return 0;
            }
            let wide: Vec<u16> = path.encode_utf16().collect();
            let mut counter: isize = 0;
            if unsafe { PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &mut counter) } == 0
            {
                counter
            } else {
                0
            }
        };

        let pagefile_drives = read_pagefile_drives();
        let mut buf = [0u16; 256];
        let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
        let mut drives = Vec::new();
        let mut pos = 0usize;
        while pos < len && pos < buf.len() {
            let end = buf[pos..].iter().position(|&c| c == 0).unwrap_or(0);
            if end == 0 {
                break;
            }
            let root_slice = &buf[pos..pos + end + 1];
            let root_str = String::from_utf16_lossy(&buf[pos..pos + end]);
            pos += end + 1;

            if unsafe { GetDriveTypeW(PCWSTR(root_slice.as_ptr())) } != 3 {
                continue;
            }

            let letter = root_str.chars().next().unwrap_or('C').to_ascii_uppercase().to_string();
            let mut free_avail = 0u64;
            let mut total = 0u64;
            let mut total_free = 0u64;
            let (total_gb, free_gb) = if unsafe {
                GetDiskFreeSpaceExW(
                    PCWSTR(root_slice.as_ptr()),
                    Some(&mut free_avail),
                    Some(&mut total),
                    Some(&mut total_free),
                )
            }
            .is_ok()
                && total > 0
            {
                (
                    total as f64 / 1024.0 / 1024.0 / 1024.0,
                    free_avail as f64 / 1024.0 / 1024.0 / 1024.0,
                )
            } else {
                (0.0, 0.0)
            };

            let mut vol_name = [0u16; 64];
            let label = if unsafe {
                GetVolumeInformationW(
                    PCWSTR(root_slice.as_ptr()),
                    Some(&mut vol_name),
                    None,
                    None,
                    None,
                    None,
                )
            }
            .is_ok()
            {
                let lbl = String::from_utf16_lossy(&vol_name)
                    .trim_end_matches('\0')
                    .trim()
                    .to_string();
                if lbl.is_empty() {
                    format!("Local Disk ({total_gb:.0} GB)")
                } else {
                    format!("{lbl} ({total_gb:.0} GB)")
                }
            } else {
                format!("Local Disk ({total_gb:.0} GB)")
            };

            let active_counter = add_counter(format!("\\LogicalDisk({letter}:)\\% Disk Time\0"));
            let resp_counter = add_counter(format!("\\LogicalDisk({letter}:)\\Avg. Disk sec/Transfer\0"));
            let read_counter = add_counter(format!("\\LogicalDisk({letter}:)\\Disk Read Bytes/sec\0"));
            let write_counter = add_counter(format!("\\LogicalDisk({letter}:)\\Disk Write Bytes/sec\0"));
            let is_system_disk = letter.chars().next() == Some(sys_drive);
            let has_page_file = letter
                .chars()
                .next()
                .map(|c| pagefile_drives.contains(&c))
                .unwrap_or(false);
            let (model, disk_type) = read_drive_hardware_info(&letter);
            let model = if model.is_empty() { label.clone() } else { model };

            drives.push(DriveSampleInfo {
                letter,
                label,
                model,
                disk_type,
                total_gb,
                free_gb,
                is_system_disk,
                has_page_file,
                active_counter,
                resp_counter,
                read_counter,
                write_counter,
            });
        }

        let gpu_counters: Vec<isize> = gpu_luids
            .iter()
            .map(|luid| {
                let path = format!(
                    "\\GPU Engine(*luid_0x{:08X}_0x{:08X}*engtype_3D)\\Utilization Percentage\0",
                    luid.HighPart as u32, luid.LowPart
                );
                add_counter(path)
            })
            .collect();
        let cpu_temp_counter =
            add_counter("\\Thermal Zone Information(*)\\Temperature\0".to_string());
        if has_query {
            unsafe {
                let _ = PdhCollectQueryData(query);
            }
        }

        (
            if has_query { query } else { 0 },
            drives,
            gpu_counters,
            cpu_temp_counter,
        )
    }

    fn read_pdh_counter(counter: isize) -> f64 {
        use windows::Win32::System::Performance::{
            PdhGetFormattedCounterValue, PDH_FMT_COUNTERVALUE, PDH_FMT_DOUBLE,
        };
        if counter == 0 {
            return 0.0;
        }
        let mut val = PDH_FMT_COUNTERVALUE::default();
        if unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut val) } == 0 {
            let v = unsafe { val.Anonymous.doubleValue };
            if v.is_finite() {
                return v.max(0.0);
            }
        }
        0.0
    }

    fn sample_networks(
        prev_map: &mut std::collections::HashMap<u64, (u64, u64)>,
        prev_time: &mut std::time::Instant,
    ) -> Vec<NetworkStat> {
        use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
        use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;

        let now = std::time::Instant::now();
        let elapsed = now.duration_since(*prev_time).as_secs_f64().max(0.2);
        *prev_time = now;

        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if unsafe { GetIfTable2(&mut table_ptr) }.is_err() || table_ptr.is_null() {
            return Vec::new();
        }

        let ip_map = read_interface_ips();
        let mut nets = Vec::new();
        let mut eth_count = 0usize;
        let mut wifi_count = 0usize;

        unsafe {
            let count = (*table_ptr).NumEntries as usize;
            let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
            for row in rows {
                if row.OperStatus != IfOperStatusUp || (row.Type != 6 && row.Type != 71) {
                    continue;
                }
                let desc = String::from_utf16_lossy(&row.Description)
                    .trim_end_matches('\0')
                    .trim()
                    .to_string();
                let desc_lower = desc.to_ascii_lowercase();
                if desc.is_empty()
                    || desc_lower.contains("wan miniport")
                    || desc_lower.contains("loopback")
                    || desc_lower.contains("qos packet scheduler")
                    || desc_lower.contains("filter")
                    || desc_lower.contains("npcap")
                {
                    continue;
                }

                let luid = row.InterfaceLuid.Value;
                let (prev_in, prev_out) =
                    prev_map.get(&luid).copied().unwrap_or((row.InOctets, row.OutOctets));
                prev_map.insert(luid, (row.InOctets, row.OutOctets));

                let d_in = row.InOctets.saturating_sub(prev_in);
                let d_out = row.OutOctets.saturating_sub(prev_out);
                let recv_mbps = (d_in as f64 * 8.0) / elapsed / 1_000_000.0;
                let send_mbps = (d_out as f64 * 8.0) / elapsed / 1_000_000.0;
                let link_mbps = ((row.TransmitLinkSpeed.max(row.ReceiveLinkSpeed)) as f64
                    / 1_000_000.0)
                    .max(1.0);
                let util = (((recv_mbps + send_mbps) / link_mbps) * 100.0).clamp(0.0, 100.0) as f32;

                let title = if row.Type == 71 {
                    wifi_count += 1;
                    if wifi_count == 1 {
                        "Wi-Fi".to_string()
                    } else {
                        format!("Wi-Fi {wifi_count}")
                    }
                } else {
                    eth_count += 1;
                    if eth_count == 1 {
                        "Ethernet".to_string()
                    } else {
                        format!("Ethernet {eth_count}")
                    }
                };

                let conn_type = if row.Type == 71 { "Wi-Fi" } else { "Ethernet" }.to_string();
                let (ipv4, ipv6) = ip_map.get(&luid).cloned().unwrap_or_default();
                let idx = nets.len();
                nets.push(NetworkStat {
                    id: format!("net_{idx}"),
                    title,
                    adapter_name: desc,
                    conn_type,
                    ipv4,
                    ipv6,
                    send_mbps,
                    recv_mbps,
                    link_mbps,
                    utilization_percent: util,
                });
            }
            FreeMibTable(table_ptr as *const _);
        }

        nets
    }

    fn read_interface_ips() -> std::collections::HashMap<u64, (String, String)> {
        use std::net::{Ipv4Addr, Ipv6Addr};
        use windows::Win32::NetworkManagement::IpHelper::{
            FreeMibTable, GetUnicastIpAddressTable, MIB_UNICASTIPADDRESS_TABLE,
        };
        use windows::Win32::Networking::WinSock::ADDRESS_FAMILY;
        let mut map: std::collections::HashMap<u64, (String, String)> =
            std::collections::HashMap::new();
        let mut table_ptr: *mut MIB_UNICASTIPADDRESS_TABLE = std::ptr::null_mut();
        if unsafe { GetUnicastIpAddressTable(ADDRESS_FAMILY(0), &mut table_ptr) }.is_err()
            || table_ptr.is_null()
        {
            return map;
        }
        unsafe {
            let count = (*table_ptr).NumEntries as usize;
            let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
            for row in rows {
                let luid = row.InterfaceLuid.Value;
                let entry = map.entry(luid).or_default();
                let family = row.Address.si_family.0;
                if family == 2 && entry.0.is_empty() {
                    let b = row.Address.Ipv4.sin_addr.S_un.S_un_b;
                    let ip = Ipv4Addr::new(b.s_b1, b.s_b2, b.s_b3, b.s_b4);
                    if !ip.is_loopback() && !ip.is_link_local() {
                        entry.0 = ip.to_string();
                    }
                } else if family == 23 && entry.1.is_empty() {
                    let bytes = row.Address.Ipv6.sin6_addr.u.Byte;
                    let ip = Ipv6Addr::from(bytes);
                    if !ip.is_loopback() && (bytes[0] != 0xfe || (bytes[1] & 0xc0) != 0x80) {
                        entry.1 = ip.to_string();
                    }
                }
            }
            FreeMibTable(table_ptr as *const _);
        }
        map
    }

    fn read_cpu_topology() -> CpuTopology {
        use windows::Win32::System::SystemInformation::{
            GetLogicalProcessorInformationEx, RelationCache, RelationProcessorCore,
            RelationProcessorPackage, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
        };
        use windows::Win32::System::Threading::{
            IsProcessorFeaturePresent, PF_VIRT_FIRMWARE_ENABLED,
        };

        let virtualization_enabled =
            unsafe { IsProcessorFeaturePresent(PF_VIRT_FIRMWARE_ENABLED) }.as_bool();

        let mut len = 0u32;
        unsafe {
            let _ = GetLogicalProcessorInformationEx(
                windows::Win32::System::SystemInformation::RelationAll,
                None,
                &mut len,
            );
        }
        if len == 0 {
            return CpuTopology {
                sockets: 1,
                physical_cores: 1,
                l1_cache_kb: 0,
                l2_cache_mb: 0.0,
                l3_cache_mb: 0.0,
                virtualization_enabled,
            };
        }

        let mut buf = vec![0u8; len as usize];
        if unsafe {
            GetLogicalProcessorInformationEx(
                windows::Win32::System::SystemInformation::RelationAll,
                Some(buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
                &mut len,
            )
        }
        .is_err()
        {
            return CpuTopology {
                sockets: 1,
                physical_cores: 1,
                l1_cache_kb: 0,
                l2_cache_mb: 0.0,
                l3_cache_mb: 0.0,
                virtualization_enabled,
            };
        }

        let mut sockets = 0usize;
        let mut physical_cores = 0usize;
        let mut l1_bytes = 0u64;
        let mut l2_bytes = 0u64;
        let mut l3_bytes = 0u64;

        let mut offset = 0usize;
        while offset + std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>() <= len as usize
        {
            let info = unsafe {
                &*(buf.as_ptr().add(offset) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)
            };
            if info.Size == 0 {
                break;
            }
            if info.Relationship == RelationProcessorPackage {
                sockets += 1;
            } else if info.Relationship == RelationProcessorCore {
                physical_cores += 1;
            } else if info.Relationship == RelationCache {
                let cache = unsafe { &info.Anonymous.Cache };
                match cache.Level {
                    1 => l1_bytes += cache.CacheSize as u64,
                    2 => l2_bytes += cache.CacheSize as u64,
                    3 => l3_bytes += cache.CacheSize as u64,
                    _ => {}
                }
            }
            offset += info.Size as usize;
        }

        CpuTopology {
            sockets: sockets.max(1),
            physical_cores: physical_cores.max(1),
            l1_cache_kb: l1_bytes / 1024,
            l2_cache_mb: l2_bytes as f64 / 1024.0 / 1024.0,
            l3_cache_mb: l3_bytes as f64 / 1024.0 / 1024.0,
            virtualization_enabled,
        }
    }

    fn read_performance_info() -> (u32, u32, u32, f64, f64, f64) {
        use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
        let mut pi = PERFORMANCE_INFORMATION {
            cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32,
            ..Default::default()
        };
        if unsafe { GetPerformanceInfo(&mut pi, pi.cb) }.is_err() {
            return (0, 0, 0, 0.0, 0.0, 0.0);
        }
        let page = pi.PageSize as f64;
        let cached_gb = (pi.SystemCache as f64 * page) / 1024.0 / 1024.0 / 1024.0;
        let paged_mb = (pi.KernelPaged as f64 * page) / 1024.0 / 1024.0;
        let nonpaged_mb = (pi.KernelNonpaged as f64 * page) / 1024.0 / 1024.0;
        (
            pi.ProcessCount,
            pi.ThreadCount,
            pi.HandleCount,
            cached_gb,
            paged_mb,
            nonpaged_mb,
        )
    }

    fn read_live_cpu_ghz(logical_cores: usize, fallback_ghz: f32) -> f32 {
        use windows::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation};
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct ProcessorPowerInfo {
            number: u32,
            max_mhz: u32,
            current_mhz: u32,
            mhz_limit: u32,
            max_idle_state: u32,
            current_idle_state: u32,
        }

        let count = logical_cores.max(1);
        let mut infos = vec![ProcessorPowerInfo::default(); count];
        let byte_len = (count * std::mem::size_of::<ProcessorPowerInfo>()) as u32;
        let status = unsafe {
            CallNtPowerInformation(
                ProcessorInformation,
                None,
                0,
                Some(infos.as_mut_ptr() as *mut _),
                byte_len,
            )
        };
        if status.0 == 0 && !infos.is_empty() {
            let sum: u64 = infos.iter().map(|i| i.current_mhz as u64).sum();
            let avg_mhz = sum as f32 / infos.len() as f32;
            if avg_mhz > 100.0 {
                return avg_mhz / 1000.0;
            }
        }
        fallback_ghz
    }

    fn read_nvidia_gpu_temp() -> Option<u32> {
        use windows::core::{PCSTR, PCWSTR};
        use windows::Win32::Foundation::FreeLibrary;
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

        let dll: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
        let Ok(hmod) = (unsafe { LoadLibraryW(PCWSTR(dll.as_ptr())) }) else {
            return None;
        };

        let result = (|| {
            type NvmlInit = unsafe extern "C" fn() -> i32;
            type NvmlShutdown = unsafe extern "C" fn() -> i32;
            type NvmlGetHandle = unsafe extern "C" fn(u32, *mut *mut std::ffi::c_void) -> i32;
            type NvmlGetTemp =
                unsafe extern "C" fn(*mut std::ffi::c_void, u32, *mut u32) -> i32;

            let p_init = unsafe { GetProcAddress(hmod, PCSTR(b"nvmlInit_v2\0".as_ptr())) }?;
            let p_shut = unsafe { GetProcAddress(hmod, PCSTR(b"nvmlShutdown\0".as_ptr())) }?;
            let p_handle =
                unsafe { GetProcAddress(hmod, PCSTR(b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr())) }?;
            let p_temp =
                unsafe { GetProcAddress(hmod, PCSTR(b"nvmlDeviceGetTemperature\0".as_ptr())) }?;

            let init: NvmlInit = unsafe { std::mem::transmute(p_init) };
            let shut: NvmlShutdown = unsafe { std::mem::transmute(p_shut) };
            let get_handle: NvmlGetHandle = unsafe { std::mem::transmute(p_handle) };
            let get_temp: NvmlGetTemp = unsafe { std::mem::transmute(p_temp) };

            if unsafe { init() } != 0 {
                return None;
            }
            let mut dev: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut temp: u32 = 0;
            let got = unsafe { get_handle(0, &mut dev) == 0 && get_temp(dev, 0, &mut temp) == 0 };
            unsafe {
                let _ = shut();
            }
            if got {
                Some(temp)
            } else {
                None
            }
        })();

        unsafe {
            let _ = FreeLibrary(hmod);
        }
        result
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

            if is_protected_process(Some(pid), &name, None) {
                result.push(ProcessSnapshot {
                    pid,
                    name,
                    exe_path: None,
                    memory_mb: 0,
                    priority: None,
                    affinity_mask: None,
                    is_protected: true,
                    can_modify: false,
                });
            } else {
                let (exe_path, memory_mb, priority, affinity_mask, can_open_set) =
                    inspect_process(pid);
                let is_protected = is_protected_process(Some(pid), &name, exe_path.as_deref());
                let can_modify = !is_protected && can_open_set;

                result.push(ProcessSnapshot {
                    pid,
                    name,
                    exe_path,
                    memory_mb,
                    priority,
                    affinity_mask,
                    is_protected,
                    can_modify,
                });
            }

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
        bool,
    ) {
        if pid <= 4 {
            return (None, 0, None, None, false);
        }

        let Ok(handle) =
            (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return (None, 0, None, None, false);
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

        let can_open_set = unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, pid) }
            .map(|h| {
                let _g = OwnedHandle(h);
                true
            })
            .unwrap_or(false);

        (exe_path, memory_mb, priority, affinity_mask, can_open_set)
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
