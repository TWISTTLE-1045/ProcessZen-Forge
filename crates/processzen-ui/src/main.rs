#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use app::ProcessZenForgeApp;
use eframe::egui;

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

fn main() -> eframe::Result<()> {
    #[cfg(windows)]
    let _instance_guard = match acquire_single_instance_mutex() {
        Some(h) => h,
        None => return Ok(()),
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 640.0])
            .with_min_inner_size([760.0, 500.0])
            .with_title("ProcessZen Forge"),
        ..Default::default()
    };

    eframe::run_native(
        "ProcessZen Forge",
        options,
        Box::new(|cc| Ok(Box::new(ProcessZenForgeApp::new(cc)))),
    )
}
