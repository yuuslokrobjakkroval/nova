//! Small pictures of screens and windows for the Record page's source picker: GDI copies,
//! scaled down and returned as PNG data URLs.

use std::ffi::c_void;
use std::ptr::null_mut;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use scaler_core::cursor::Rect;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HALFTONE, HDC,
    ReleaseDC, SRCCOPY, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsWindow};

/// PrintWindow flag: include DirectX / GPU-drawn content (Windows 8.1+).
const PW_RENDERFULLCONTENT: u32 = 2;

/// A screen (its rectangle in desktop pixels), at most `max_w` pixels wide.
pub fn monitor(rect: Rect, max_w: u32) -> Option<String> {
    unsafe {
        let screen = GetDC(null_mut());
        let pic = scaled(screen, rect.left, rect.top, rect.width as i32, rect.height as i32, max_w);
        ReleaseDC(null_mut(), screen);
        pic.map(|(w, h, rgb)| png_url(w, h, &rgb))
    }
}

/// A window as it looks even when others cover it; None while minimized or gone.
pub fn window(hwnd: u64, max_w: u32) -> Option<String> {
    let h = hwnd as usize as HWND;
    unsafe {
        if IsWindow(h) == 0 || IsIconic(h) != 0 {
            return None;
        }
        let mut wr: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut wr);
        let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
        if ww < 2 || wh < 2 {
            return None;
        }
        // The visible frame (without the invisible resize borders PrintWindow also draws).
        let mut fr: RECT = std::mem::zeroed();
        let ok = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut fr as *mut RECT as *mut c_void, std::mem::size_of::<RECT>() as u32) == 0;
        let (x, y, w, hh) = if ok { (fr.left - wr.left, fr.top - wr.top, fr.right - fr.left, fr.bottom - fr.top) } else { (0, 0, ww, wh) };

        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, ww, wh);
        let old = SelectObject(mem, bmp);
        let printed = PrintWindow(h, mem, PW_RENDERFULLCONTENT) != 0;
        let pic = if printed { scaled(mem, x.max(0), y.max(0), w.min(ww), hh.min(wh), max_w) } else { None };
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        pic.map(|(w, h, rgb)| png_url(w, h, &rgb))
    }
}

/// Copy (sx, sy, sw, sh) of `src`, scaled to at most `max_w` wide, as RGB rows.
unsafe fn scaled(src: HDC, sx: i32, sy: i32, sw: i32, sh: i32, max_w: u32) -> Option<(u32, u32, Vec<u8>)> {
    if sw < 1 || sh < 1 {
        return None;
    }
    let k = (max_w as f64 / sw as f64).min(1.0);
    let (tw, th) = (((sw as f64 * k).round() as i32).max(1), ((sh as f64 * k).round() as i32).max(1));
    unsafe {
        let mem = CreateCompatibleDC(src);
        let bmp = CreateCompatibleBitmap(src, tw, th);
        let old = SelectObject(mem, bmp);
        SetStretchBltMode(mem, HALFTONE as _);
        SetBrushOrgEx(mem, 0, 0, null_mut::<POINT>());
        let ok = StretchBlt(mem, 0, 0, tw, th, src, sx, sy, sw, sh, SRCCOPY) != 0;
        SelectObject(mem, old);

        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = tw;
        bi.bmiHeader.biHeight = -th; // top-down rows
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bgra = vec![0u8; (tw * th * 4) as usize];
        let rows = if ok { GetDIBits(mem, bmp, 0, th as u32, bgra.as_mut_ptr() as *mut c_void, &mut bi, DIB_RGB_COLORS) } else { 0 };
        DeleteObject(bmp);
        DeleteDC(mem);
        if rows == 0 {
            return None;
        }
        let rgb = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        Some((tw as u32, th as u32, rgb))
    }
}

fn png_url(w: u32, h: u32, rgb: &[u8]) -> String {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        if let Ok(mut wr) = enc.write_header() {
            let _ = wr.write_image_data(rgb);
        }
    }
    format!("data:image/png;base64,{}", B64.encode(&out))
}
