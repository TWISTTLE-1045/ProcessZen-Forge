#[cfg(windows)]
pub mod win_tray_menu {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::sync::Once;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, RoundRect,
        SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
        DEFAULT_CHARSET, DEFAULT_PITCH, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FW_NORMAL,
        FW_SEMIBOLD, OUT_DEFAULT_PRECIS, PS_NULL, TRANSPARENT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED};
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        PostMessageW, RegisterClassW, SetForegroundWindow, TrackPopupMenuEx, CW_USEDEFAULT,
        MF_DISABLED, MF_ENABLED, MF_OWNERDRAW, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN,
        TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_DRAWITEM, WM_MEASUREITEM, WM_NULL, WNDCLASSW,
        WS_POPUP,
    };

    pub const CMD_OPEN: u32 = 1001;
    pub const CMD_SETTINGS: u32 = 1002;
    pub const CMD_SEP: u32 = 1003;
    pub const CMD_EXIT: u32 = 1004;

    static MENU_OPEN: AtomicBool = AtomicBool::new(false);
    static MENU_DARK: AtomicBool = AtomicBool::new(true);
    static MENU_SCALE_PCT: AtomicI32 = AtomicI32::new(100);
    static REGISTER_ONCE: Once = Once::new();

    const CLASS_NAME: &str = "ProcessZenForgeTrayMenuHost";

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
    }

    fn scale_px(base: i32) -> i32 {
        let pct = MENU_SCALE_PCT.load(Ordering::Relaxed).max(100);
        (base * pct + 50) / 100
    }

    fn item_label(id: u32) -> &'static str {
        match id {
            CMD_OPEN => "Open App",
            CMD_SETTINGS => "Settings",
            CMD_EXIT => "Exit App",
            _ => "",
        }
    }

    unsafe extern "system" fn host_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_MEASUREITEM => {
                let mis = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
                mis.itemWidth = scale_px(184) as u32;
                if mis.itemID == CMD_SEP {
                    mis.itemHeight = scale_px(11) as u32;
                } else {
                    mis.itemHeight = scale_px(38) as u32;
                }
                LRESULT(1)
            }
            WM_DRAWITEM => {
                let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
                let hdc = dis.hDC;
                let rc = dis.rcItem;
                let is_dark = MENU_DARK.load(Ordering::Relaxed);
                let is_hover = (dis.itemState.0 & ODS_SELECTED.0) != 0;
                let is_exit = dis.itemID == CMD_EXIT;

                // Paint full row background matching Windows 11 native dark/light menu surface
                let bg_color = if is_dark {
                    rgb(43, 43, 43)
                } else {
                    rgb(249, 249, 249)
                };
                let bg_brush = CreateSolidBrush(bg_color);
                FillRect(hdc, &rc, bg_brush);
                let _ = DeleteObject(bg_brush);

                if dis.itemID == CMD_SEP {
                    let sep_color = if is_dark {
                        rgb(68, 68, 68)
                    } else {
                        rgb(224, 224, 228)
                    };
                    let mid_y = (rc.top + rc.bottom) / 2;
                    let sep_rc = RECT {
                        left: rc.left + scale_px(10),
                        top: mid_y,
                        right: rc.right - scale_px(10),
                        bottom: mid_y + 1,
                    };
                    let sep_brush = CreateSolidBrush(sep_color);
                    FillRect(hdc, &sep_rc, sep_brush);
                    let _ = DeleteObject(sep_brush);
                    return LRESULT(1);
                }

                // Rounded Windows 11 hover pill
                if is_hover {
                    let hover_color = if is_exit {
                        if is_dark {
                            rgb(74, 34, 34)
                        } else {
                            rgb(252, 232, 232)
                        }
                    } else if is_dark {
                        rgb(60, 60, 60)
                    } else {
                        rgb(236, 236, 240)
                    };
                    let hover_brush = CreateSolidBrush(hover_color);
                    let null_pen = CreatePen(PS_NULL, 0, COLORREF(0));
                    let old_brush = SelectObject(hdc, hover_brush);
                    let old_pen = SelectObject(hdc, null_pen);
                    let pad_x = scale_px(4);
                    let pad_y = scale_px(2);
                    let rad = scale_px(8);
                    let _ = RoundRect(
                        hdc,
                        rc.left + pad_x,
                        rc.top + pad_y,
                        rc.right - pad_x,
                        rc.bottom - pad_y,
                        rad,
                        rad,
                    );
                    SelectObject(hdc, old_brush);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(hover_brush);
                    let _ = DeleteObject(null_pen);
                }

                // Crisp Windows 11 Segoe UI Variable Text
                let font_name = to_wide("Segoe UI Variable Text");
                let font_height = -scale_px(15);
                let weight = if is_exit { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32;
                let hfont = CreateFontW(
                    font_height,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET.0 as u32,
                    OUT_DEFAULT_PRECIS.0 as u32,
                    CLIP_DEFAULT_PRECIS.0 as u32,
                    CLEARTYPE_QUALITY.0 as u32,
                    DEFAULT_PITCH.0 as u32,
                    PCWSTR(font_name.as_ptr()),
                );
                let old_font = SelectObject(hdc, hfont);
                SetBkMode(hdc, TRANSPARENT);

                let text_color = if is_exit {
                    if is_dark {
                        rgb(255, 107, 107)
                    } else {
                        rgb(201, 42, 42)
                    }
                } else if is_dark {
                    rgb(245, 245, 247)
                } else {
                    rgb(24, 26, 34)
                };
                SetTextColor(hdc, text_color);

                let mut text_rc = RECT {
                    left: rc.left + scale_px(16),
                    top: rc.top,
                    right: rc.right - scale_px(14),
                    bottom: rc.bottom,
                };
                let mut label_w = to_wide(item_label(dis.itemID));
                let _ = label_w.pop(); // remove trailing null for slice len
                DrawTextW(
                    hdc,
                    &mut label_w,
                    &mut text_rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );

                SelectObject(hdc, old_font);
                let _ = DeleteObject(hfont);
                LRESULT(1)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub fn show_menu_async<F>(x: i32, y: i32, is_dark: bool, scale: f64, on_select: F)
    where
        F: FnOnce(u32) + Send + 'static,
    {
        if MENU_OPEN.swap(true, Ordering::SeqCst) {
            return;
        }
        MENU_DARK.store(is_dark, Ordering::Relaxed);
        MENU_SCALE_PCT.store((scale * 100.0).round() as i32, Ordering::Relaxed);

        std::thread::spawn(move || {
            let selected = unsafe { show_menu_blocking(x, y) };
            MENU_OPEN.store(false, Ordering::SeqCst);
            if selected != 0 {
                on_select(selected);
            }
        });
    }

    unsafe fn show_menu_blocking(x: i32, y: i32) -> u32 {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_w = to_wide(CLASS_NAME);

        REGISTER_ONCE.call_once(|| {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(host_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        });

        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_w.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        ) {
            Ok(h) => h,
            Err(_) => return 0,
        };

        let hmenu = match CreatePopupMenu() {
            Ok(m) => m,
            Err(_) => {
                let _ = DestroyWindow(hwnd);
                return 0;
            }
        };

        let _ = AppendMenuW(hmenu, MF_OWNERDRAW | MF_ENABLED, CMD_OPEN as usize, PCWSTR::null());
        let _ = AppendMenuW(
            hmenu,
            MF_OWNERDRAW | MF_ENABLED,
            CMD_SETTINGS as usize,
            PCWSTR::null(),
        );
        let _ = AppendMenuW(
            hmenu,
            MF_OWNERDRAW | MF_DISABLED,
            CMD_SEP as usize,
            PCWSTR::null(),
        );
        let _ = AppendMenuW(hmenu, MF_OWNERDRAW | MF_ENABLED, CMD_EXIT as usize, PCWSTR::null());

        let _ = SetForegroundWindow(hwnd);
        let flags = (TPM_RIGHTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0;
        let cmd = TrackPopupMenuEx(hmenu, flags, x, y, hwnd, None).0 as u32;
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));

        let _ = DestroyMenu(hmenu);
        let _ = DestroyWindow(hwnd);
        cmd
    }
}
