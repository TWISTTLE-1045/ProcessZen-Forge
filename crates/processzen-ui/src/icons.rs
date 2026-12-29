#[cfg(windows)]
pub mod win_icons {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP,
        BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::{
        SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
    };
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    struct OwnedIcon(HICON);
    impl Drop for OwnedIcon {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = DestroyIcon(self.0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn extract_icon_data_url(exe_path: Option<&str>) -> Option<String> {
        let hicon = match exe_path {
            Some(path) if !path.is_empty() => get_file_icon(path).or_else(get_default_exe_icon),
            _ => get_default_exe_icon(),
        }?;
        let _icon_guard = OwnedIcon(hicon);
        hicon_to_bmp_data_url(hicon)
    }

    fn get_file_icon(path: &str) -> Option<HICON> {
        let wide = to_wide(path);
        let mut shfi = SHFILEINFOW::default();
        let res = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if res == 0 || shfi.hIcon.is_invalid() {
            None
        } else {
            Some(shfi.hIcon)
        }
    }

    fn get_default_exe_icon() -> Option<HICON> {
        let wide = to_wide("default.exe");
        let mut shfi = SHFILEINFOW::default();
        let res = unsafe {
            SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
            )
        };
        if res == 0 || shfi.hIcon.is_invalid() {
            None
        } else {
            Some(shfi.hIcon)
        }
    }

    fn hicon_to_bmp_data_url(hicon: HICON) -> Option<String> {
        let mut icon_info = ICONINFO::default();
        unsafe {
            GetIconInfo(hicon, &mut icon_info).ok()?;
        }

        let result = (|| {
            let color_bmp = icon_info.hbmColor;
            let mask_bmp = icon_info.hbmMask;
            if color_bmp.is_invalid() {
                return None;
            }

            let mut bm = BITMAP::default();
            let got = unsafe {
                GetObjectW(
                    color_bmp,
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut _ as *mut _),
                )
            };
            if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
                return None;
            }

            let w = bm.bmWidth;
            let h = bm.bmHeight;
            let mut pixels = vec![0u8; (w * h * 4) as usize];

            let hdc = unsafe { CreateCompatibleDC(None) };
            if hdc.is_invalid() {
                return None;
            }

            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let scan = unsafe {
                GetDIBits(
                    hdc,
                    color_bmp,
                    0,
                    h as u32,
                    Some(pixels.as_mut_ptr() as *mut _),
                    &mut bi,
                    DIB_RGB_COLORS,
                )
            };

            if scan == 0 {
                unsafe {
                    let _ = DeleteDC(hdc);
                }
                return None;
            }

            // If all alpha bytes are 0 (legacy icon without alpha channel), apply mask_bmp
            let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
            if !has_alpha && !mask_bmp.is_invalid() {
                let mut mask_pixels = vec![0u8; (w * h * 4) as usize];
                let mask_scan = unsafe {
                    GetDIBits(
                        hdc,
                        mask_bmp,
                        0,
                        h as u32,
                        Some(mask_pixels.as_mut_ptr() as *mut _),
                        &mut bi,
                        DIB_RGB_COLORS,
                    )
                };
                if mask_scan != 0 {
                    for (px, mpx) in pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4)) {
                        px[3] = if mpx[0] == 0 { 255 } else { 0 };
                    }
                }
            }

            unsafe {
                let _ = DeleteDC(hdc);
            }

            let bmp = encode_bgra_bmp_v5(w as u32, h as u32, &pixels);
            Some(format!("data:image/bmp;base64,{}", base64_encode(&bmp)))
        })();

        unsafe {
            if !icon_info.hbmColor.is_invalid() {
                let _ = DeleteObject(icon_info.hbmColor);
            }
            if !icon_info.hbmMask.is_invalid() {
                let _ = DeleteObject(icon_info.hbmMask);
            }
        }

        result
    }

    fn encode_bgra_bmp_v5(width: u32, height: u32, bgra_top_down: &[u8]) -> Vec<u8> {
        const FILE_HEADER_SIZE: u32 = 14;
        const V5_HEADER_SIZE: u32 = 124;
        let pixel_offset = FILE_HEADER_SIZE + V5_HEADER_SIZE;
        let image_size = bgra_top_down.len() as u32;
        let file_size = pixel_offset + image_size;

        let mut out = Vec::with_capacity(file_size as usize);
        // BITMAPFILEHEADER (14 bytes)
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&file_size.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&pixel_offset.to_le_bytes());

        // BITMAPV5HEADER (124 bytes)
        out.extend_from_slice(&V5_HEADER_SIZE.to_le_bytes());
        out.extend_from_slice(&(width as i32).to_le_bytes());
        out.extend_from_slice(&(-(height as i32)).to_le_bytes()); // top-down
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bpp
        out.extend_from_slice(&3u32.to_le_bytes()); // BI_BITFIELDS
        out.extend_from_slice(&image_size.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // x ppm
        out.extend_from_slice(&0u32.to_le_bytes()); // y ppm
        out.extend_from_slice(&0u32.to_le_bytes()); // clr used
        out.extend_from_slice(&0u32.to_le_bytes()); // clr important
        out.extend_from_slice(&0x00FF0000u32.to_le_bytes()); // red mask
        out.extend_from_slice(&0x0000FF00u32.to_le_bytes()); // green mask
        out.extend_from_slice(&0x000000FFu32.to_le_bytes()); // blue mask
        out.extend_from_slice(&0xFF000000u32.to_le_bytes()); // alpha mask
        out.extend_from_slice(b"BGRs"); // LCS_sRGB
        out.resize((pixel_offset) as usize, 0); // remaining V5 fields = 0
        out.extend_from_slice(bgra_top_down);
        out
    }

    fn base64_encode(data: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
        for chunk in data.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
            let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 0x3F) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 0x3F) as usize] as char
            } else {
                '='
            });
        }
        out
    }
}
