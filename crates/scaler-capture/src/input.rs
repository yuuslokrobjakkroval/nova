//! Windows input polling: cursor position and shape, mouse buttons, "a key went down",
//! monitors.

use std::ptr::null_mut;

use scaler_core::cursor::{Rect, Shape};
use windows_sys::Win32::Foundation::{BOOL, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows_sys::Win32::Media::timeBeginPeriod;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, GA_ROOT, GetAncestor, GetCursorInfo, GetWindowThreadProcessId, IDC_HAND, IDC_IBEAM, LoadCursorW, WindowFromPoint,
};

use crate::recorder::Sample;

const MONITORINFOF_PRIMARY: u32 = 1;

/// Report physical pixels (not DPI-scaled ones) and allow 1 ms sleeps. Call once at startup.
pub fn init() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        timeBeginPeriod(1);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Monitor {
    pub index: usize,
    pub rect: Rect,
    pub primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data as *mut Vec<Monitor>) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(h, &mut info) } != 0 {
            let r = info.rcMonitor;
            list.push(Monitor {
                index: list.len(),
                rect: Rect { left: r.left, top: r.top, width: (r.right - r.left) as u32, height: (r.bottom - r.top) as u32 },
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        1
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(collect), &mut list as *mut Vec<Monitor> as LPARAM);
    }
    list
}

pub struct Poller {
    keys_down: [bool; 256],
    /// The system's I-beam and hand cursors (handles, as numbers so the poller can move
    /// between threads), to tell which one is showing.
    text: usize,
    hand: usize,
}

impl Default for Poller {
    fn default() -> Self {
        Self::new()
    }
}

impl Poller {
    pub fn new() -> Self {
        let load = |id| unsafe { LoadCursorW(null_mut(), id) } as usize;
        Poller { keys_down: [false; 256], text: load(IDC_IBEAM), hand: load(IDC_HAND) }
    }

    fn down(vk: i32) -> bool {
        unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
    }

    pub fn poll(&mut self) -> Option<Sample> {
        let mut info: CURSORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        if unsafe { GetCursorInfo(&mut info) } == 0 {
            return None; // e.g. the secure desktop (UAC prompt) is showing
        }
        let p: POINT = info.ptScreenPos;
        let h = info.hCursor as usize;
        let shape = if info.flags & CURSOR_SHOWING == 0 {
            Shape::Hidden
        } else if h == self.text && h != 0 {
            Shape::Text
        } else if h == self.hand && h != 0 {
            Shape::Hand
        } else {
            // The arrow, and every shape Scaler does not draw (resize, busy, ...).
            Shape::Arrow
        };
        let buttons = Self::down(0x01) as u8 | (Self::down(0x02) as u8) << 1;
        // Pressing on NovaScreen itself (the recording bar's Stop, ...) is not part of the video.
        let own = buttons != 0 && own_window_at(p);
        // Any keyboard key (0x08 and up; 0x01-0x07 are mouse buttons) newly pressed?
        let mut key_pressed = false;
        for vk in 0x08..=0xFE {
            let now = Self::down(vk);
            if now && !self.keys_down[vk as usize] {
                key_pressed = true;
            }
            self.keys_down[vk as usize] = now;
        }
        Some(Sample { x: p.x, y: p.y, buttons, key_pressed, shape, own })
    }
}

/// Whether the window under `p` belongs to this app.
fn own_window_at(p: POINT) -> bool {
    unsafe {
        let h = WindowFromPoint(p);
        if h.is_null() {
            return false;
        }
        let root = GetAncestor(h, GA_ROOT);
        let mut pid = 0u32;
        GetWindowThreadProcessId(if root.is_null() { h } else { root }, &mut pid);
        pid == GetCurrentProcessId()
    }
}

/// Each monitor's handle (for Windows Graphics Capture) and area, in `monitors()` order.
pub fn monitor_handles() -> Vec<(u64, Rect)> {
    unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data as *mut Vec<(u64, Rect)>) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(h, &mut info) } != 0 {
            let r = info.rcMonitor;
            list.push((h as usize as u64, Rect { left: r.left, top: r.top, width: (r.right - r.left) as u32, height: (r.bottom - r.top) as u32 }));
        }
        1
    }
    let mut list: Vec<(u64, Rect)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), std::ptr::null(), Some(collect), &mut list as *mut Vec<(u64, Rect)> as LPARAM);
    }
    list
}
