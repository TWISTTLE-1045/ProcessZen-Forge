use serde::{Deserialize, Serialize};
use std::path::Path;

/// Critical Windows and ProcessZen processes that must NEVER be modified or saved as rules.
/// Blocking these prevents system instability, input freeze, or OS lockups.
const PROTECTED_PROCESS_NAMES: &[&str] = &[
    "system",
    "idle",
    "system idle process",
    "registry",
    "smss",
    "csrss",
    "wininit",
    "services",
    "lsass",
    "lsm",
    "winlogon",
    "dwm",
    "fontdrvhost",
    "svchost",
    "sihost",
    "taskhostw",
    "explorer",
    "ctfmon",
    "audiodg",
    "conhost",
    "searchindexer",
    "msmpeng",
    "nissrv",
    "securityhealthservice",
    "dashost",
    "dllhost",
    "runtimebroker",
    "wmiprvse",
    "spoolsv",
    "processzen",
    "processzen-ui",
    "processzen-service",
    "processzenforge",
    "zenforgeservice",
    "process zen",
    "process zen - forge",
    "process zen.service",
];

/// Priority levels supported by Windows and ProcessZen Forge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PriorityLevel {
    Idle,
    BelowNormal,
    Normal,
    AboveNormal,
    High,
    Realtime,
}

impl PriorityLevel {
    pub const ALL: &'static [PriorityLevel] = &[
        PriorityLevel::Idle,
        PriorityLevel::BelowNormal,
        PriorityLevel::Normal,
        PriorityLevel::AboveNormal,
        PriorityLevel::High,
        PriorityLevel::Realtime,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PriorityLevel::Idle => "Idle",
            PriorityLevel::BelowNormal => "BelowNormal",
            PriorityLevel::Normal => "Normal",
            PriorityLevel::AboveNormal => "AboveNormal",
            PriorityLevel::High => "High",
            PriorityLevel::Realtime => "Realtime",
        }
    }

    pub fn from_str_lossy(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "idle" => Some(PriorityLevel::Idle),
            "belownormal" | "below_normal" | "below normal" => Some(PriorityLevel::BelowNormal),
            "normal" => Some(PriorityLevel::Normal),
            "abovenormal" | "above_normal" | "above normal" => Some(PriorityLevel::AboveNormal),
            "high" => Some(PriorityLevel::High),
            "realtime" | "real_time" | "real time" => Some(PriorityLevel::Realtime),
            _ => None,
        }
    }

    /// Realtime priority can starve Windows input, audio, and scheduler threads.
    pub fn is_dangerous(self) -> bool {
        matches!(self, PriorityLevel::Realtime)
    }

    #[cfg(windows)]
    pub fn to_win32_flag(self) -> windows::Win32::System::Threading::PROCESS_CREATION_FLAGS {
        use windows::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, HIGH_PRIORITY_CLASS,
            IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, REALTIME_PRIORITY_CLASS,
        };
        match self {
            PriorityLevel::Idle => IDLE_PRIORITY_CLASS,
            PriorityLevel::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
            PriorityLevel::Normal => NORMAL_PRIORITY_CLASS,
            PriorityLevel::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
            PriorityLevel::High => HIGH_PRIORITY_CLASS,
            PriorityLevel::Realtime => REALTIME_PRIORITY_CLASS,
        }
    }
}

/// Returns true if a process must never be modified due to OS safety guardrails.
pub fn is_protected_process(pid: Option<u32>, process_name: &str, exe_path: Option<&str>) -> bool {
    if let Some(id) = pid {
        if id <= 4 {
            return true;
        }
    }

    let normalized = process_name
        .trim()
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .to_ascii_lowercase();

    if normalized.is_empty() || PROTECTED_PROCESS_NAMES.contains(&normalized.as_str()) {
        return true;
    }

    if let Some(path) = exe_path {
        let lower = path.to_ascii_lowercase();
        if lower.contains("\\windows\\system32\\") || lower.contains("\\windows\\syswow64\\") {
            return true;
        }
    }

    false
}

/// Validates and clamps an affinity mask against the OS-allowed system affinity mask.
/// Returns `None` if the resulting mask is 0 (which is invalid and dangerous).
pub fn validate_affinity_mask(mask: u64, system_mask: usize) -> Option<usize> {
    if mask == 0 || system_mask == 0 {
        return None;
    }
    let clamped = (mask as usize) & system_mask;
    if clamped == 0 {
        None
    } else {
        Some(clamped)
    }
}

/// Normalizes a process name by stripping trailing `.exe` and trimming whitespace.
pub fn normalize_process_name(name_or_path: &str) -> String {
    let base = Path::new(name_or_path.trim())
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name_or_path.trim());
    base.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_critical_system_processes() {
        assert!(is_protected_process(Some(0), "Idle", None));
        assert!(is_protected_process(Some(4), "System", None));
        assert!(is_protected_process(Some(1200), "svchost.exe", None));
        assert!(is_protected_process(Some(1200), "csrss", None));
        assert!(is_protected_process(Some(1200), "dwm", None));
        assert!(is_protected_process(
            Some(9999),
            "custom_tool",
            Some(r"C:\Windows\System32\custom_tool.exe")
        ));
    }

    #[test]
    fn allows_normal_games() {
        assert!(!is_protected_process(
            Some(8888),
            "SampleGame.exe",
            Some(r"D:\Games\SampleGame\bin\x64\SampleGame.exe")
        ));
    }

    #[test]
    fn rejects_zero_or_out_of_bounds_affinity() {
        assert_eq!(validate_affinity_mask(0, 0xFF), None);
        assert_eq!(validate_affinity_mask(0x100, 0xFF), None);
        assert_eq!(validate_affinity_mask(0x0F, 0xFF), Some(0x0F));
        assert_eq!(validate_affinity_mask(0xFF, 0x0F), Some(0x0F));
    }
}
