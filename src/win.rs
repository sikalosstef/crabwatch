//! Small Win32 helpers shared by the overlay and the settings window.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::*;

/// Dark context menus. Windows only exposes this through unnamed uxtheme.dll exports
/// (ordinals 133/135/136, Windows 10 1903+), the same ones Explorer and Notepad++ use.
/// On older systems the calls are skipped and menus stay light.
pub fn dark_menus(owner: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type AllowDarkModeForWindow = unsafe extern "system" fn(windows_sys::Win32::Foundation::HWND, i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    unsafe {
        let lib = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if lib.is_null() {
            return;
        }
        let ord = |n: usize| GetProcAddress(lib, n as *const u8);
        if let Some(f) = ord(135) {
            let f: SetPreferredAppMode = std::mem::transmute(f);
            f(2); // ForceDark
        }
        if let Some(f) = ord(133) {
            let f: AllowDarkModeForWindow = std::mem::transmute(f);
            f(owner, 1);
        }
        if let Some(f) = ord(136) {
            let f: FlushMenuThemes = std::mem::transmute(f);
            f();
        }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[derive(Clone)]
pub struct Monitor {
    pub rect: RECT,
    pub work: RECT,
    pub primary: bool,
}

impl Monitor {
    pub fn label(&self, i: usize) -> String {
        let w = self.rect.right - self.rect.left;
        let h = self.rect.bottom - self.rect.top;
        format!("Screen {}  ({}x{}){}", i + 1, w, h, if self.primary { "  primary" } else { "" })
    }
}

unsafe extern "system" fn enum_proc(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let list = &mut *(data as *mut Vec<Monitor>);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != 0 {
        list.push(Monitor { rect: mi.rcMonitor, work: mi.rcWork, primary: mi.dwFlags & windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY != 0 });
    }
    1
}

/// All monitors: primary first, then left-to-right.
pub fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(enum_proc), &mut list as *mut _ as LPARAM);
    }
    list.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    list
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "Crabwatch";

/// Add/remove the "start with Windows" entry for `exe`.
pub fn set_autostart(enable: bool, exe: &std::path::Path) {
    unsafe {
        let mut key: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_SET_VALUE, &mut key) != 0 {
            return;
        }
        let name = wide(RUN_NAME);
        if enable {
            let val = wide(&format!("\"{}\"", exe.display()));
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, val.as_ptr() as *const u8, (val.len() * 2) as u32);
        } else {
            RegDeleteValueW(key, name.as_ptr());
        }
        RegCloseKey(key);
    }
}

/// A 32-bit top-down DIB selected into a memory DC.
pub struct Dib {
    pub dc: HDC,
    pub bmp: HBITMAP,
    pub bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Dib {
    pub fn new(w: i32, h: i32) -> Option<Dib> {
        unsafe {
            let screen = GetDC(null_mut());
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = null_mut();
            let bmp = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(null_mut(), screen);
            if bmp.is_null() || dc.is_null() || bits.is_null() {
                return None;
            }
            SelectObject(dc, bmp);
            Some(Dib { dc, bmp, bits: bits as *mut u32, w, h })
        }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bmp);
        }
    }
}
