//! OS integration. Windows: real APIs. Other OS: test doubles driven by environment variables
//! (DDM_FAKE_MONITORS, DDM_INSTALL, DDM_SAVED_GAMES_ROOT, DDM_DCS_RUNNING, DDM_CONFIG_DIR).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub primary: bool,
}

pub fn config_dir() -> PathBuf {
    if let Ok(d) = std::env::var("DDM_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    #[cfg(windows)]
    if let Ok(a) = std::env::var("APPDATA") {
        return PathBuf::from(a).join("DCS-Display-Mapper");
    }
    dirs_home().join(".config").join("DCS-Display-Mapper")
}

fn dirs_home() -> PathBuf {
    std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).map(PathBuf::from).unwrap_or_default()
}

pub fn local_stamp() -> String {
    #[cfg(windows)]
    {
        let st = unsafe {
            let mut st = std::mem::zeroed();
            windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
            st
        };
        let st: windows_sys::Win32::Foundation::SYSTEMTIME = st;
        return format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
    }
    #[allow(unreachable_code)]
    {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
        let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
        let (y, m, d) = civil(days);
        format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02} UTC", rem / 3600, rem % 3600 / 60, rem % 60)
    }
}

#[allow(dead_code)]
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// "fr" when the Windows UI language is French, else "en".
pub fn system_lang() -> &'static str {
    #[cfg(windows)]
    {
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        return if id & 0x3ff == 0x0c { "fr" } else { "en" };
    }
    #[allow(unreachable_code)]
    match std::env::var("LANG") {
        Ok(l) if l.starts_with("fr") => "fr",
        _ => "en",
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn init() {}
    pub fn monitors() -> Vec<Monitor> {
        // tests: a file re-read at every call simulates plugging monitors in and out
        if let Ok(f) = std::env::var("DDM_FAKE_MONITORS_FILE") {
            return std::fs::read_to_string(f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        }
        std::env::var("DDM_FAKE_MONITORS").ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn saved_games_root() -> PathBuf {
        std::env::var("DDM_SAVED_GAMES_ROOT").map(PathBuf::from).unwrap_or_else(|_| dirs_home().join("Saved Games"))
    }
    pub fn install_candidates() -> Vec<PathBuf> {
        std::env::var("DDM_INSTALL").map(|s| vec![PathBuf::from(s)]).unwrap_or_default()
    }
    pub fn dcs_running() -> bool {
        std::env::var("DDM_DCS_RUNNING").map(|v| v == "1").unwrap_or(false)
    }
    pub fn open_path(p: &std::path::Path) {
        if let Ok(log) = std::env::var("DDM_OPEN_LOG") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                let _ = writeln!(f, "{}", p.display());
            }
            return;
        }
        let _ = std::process::Command::new("xdg-open").arg(p).spawn();
    }
    /// Windows only: windows of this process with that title stop taking the focus when clicked.
    pub fn no_activate(_title: &str) {}
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::Mutex;
    use windows_sys::core::GUID;
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows_sys::Win32::UI::Shell::{SHGetKnownFolderPath, ShellExecuteW};
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    fn from_wide(p: &[u16]) -> String {
        let n = p.iter().position(|&c| c == 0).unwrap_or(p.len());
        String::from_utf16_lossy(&p[..n])
    }

    pub fn init() {
        // physical pixels whatever the Windows scaling; winit sets the same, this is a safety net
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }

    static MONS: Mutex<Vec<Monitor>> = Mutex::new(Vec::new());

    unsafe extern "system" fn enum_cb(hmon: HMONITOR, _hdc: HDC, _rc: *mut RECT, _l: LPARAM) -> BOOL {
        let mut mi: MONITORINFOEXW = std::mem::zeroed();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut mi as *mut MONITORINFOEXW as *mut _) != 0 {
            let r = mi.monitorInfo.rcMonitor;
            if let Ok(mut v) = MONS.lock() {
                v.push(Monitor { name: from_wide(&mi.szDevice), x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, primary: mi.monitorInfo.dwFlags & 1 != 0 });
            }
        }
        TRUE
    }

    pub fn monitors() -> Vec<Monitor> {
        if let Ok(mut v) = MONS.lock() {
            v.clear();
        }
        unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(enum_cb), 0) };
        MONS.lock().map(|v| v.clone()).unwrap_or_default()
    }

    pub fn saved_games_root() -> PathBuf {
        // FOLDERID_SavedGames {4C5C32FF-BB9D-43b0-B5B4-2D72E54EAAA4}
        let id = GUID { data1: 0x4C5C32FF, data2: 0xBB9D, data3: 0x43b0, data4: [0xB5, 0xB4, 0x2D, 0x72, 0xE5, 0x4E, 0xAA, 0xA4] };
        unsafe {
            let mut p: *mut u16 = std::ptr::null_mut();
            if SHGetKnownFolderPath(&id, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                CoTaskMemFree(p as *const _);
                return PathBuf::from(s);
            }
        }
        dirs_home().join("Saved Games")
    }

    fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
        let (k, v) = (wide(key), wide(value));
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let r = unsafe { RegGetValueW(root, k.as_ptr(), if value.is_empty() { std::ptr::null() } else { v.as_ptr() }, RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
        (r == 0).then(|| from_wide(&buf)).filter(|s| !s.is_empty())
    }

    pub fn install_candidates() -> Vec<PathBuf> {
        let mut c = vec![];
        for k in [r"Software\Eagle Dynamics\DCS World", r"Software\Eagle Dynamics\DCS World OpenBeta"] {
            for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                if let Some(p) = reg_string(root, k, "Path") {
                    c.push(PathBuf::from(p));
                }
            }
        }
        if let Some(steam) = reg_string(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") {
            let mut libs = vec![PathBuf::from(&steam)];
            if let Ok(s) = std::fs::read_to_string(PathBuf::from(&steam).join("steamapps").join("libraryfolders.vdf")) {
                for line in s.lines() {
                    let t = line.trim();
                    if let Some(rest) = t.strip_prefix("\"path\"") {
                        let v = rest.trim().trim_matches('"').replace("\\\\", "\\");
                        libs.push(PathBuf::from(v));
                    }
                }
            }
            for l in libs {
                c.push(l.join("steamapps").join("common").join("DCSWorld"));
            }
        }
        for d in [r"C:\Program Files\Eagle Dynamics\DCS World", r"C:\Program Files\Eagle Dynamics\DCS World OpenBeta", r"D:\DCS World", r"D:\Eagle Dynamics\DCS World", r"E:\DCS World", r"F:\DCS World"] {
            c.push(PathBuf::from(d));
        }
        c
    }

    /// True when DCS.exe runs — and also when we cannot tell (fail safe: never write while unsure).
    pub fn dcs_running() -> bool {
        unsafe {
            let snap: HANDLE = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                return true;
            }
            let mut pe: PROCESSENTRY32W = std::mem::zeroed();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut found = false;
            if Process32FirstW(snap, &mut pe) != 0 {
                loop {
                    if from_wide(&pe.szExeFile).eq_ignore_ascii_case("DCS.exe") {
                        found = true;
                        break;
                    }
                    if Process32NextW(snap, &mut pe) == 0 {
                        break;
                    }
                }
            } else {
                found = true;
            }
            CloseHandle(snap);
            found
        }
    }

    pub fn open_path(p: &std::path::Path) {
        let (op, file) = (wide("open"), wide(&p.display().to_string()));
        unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    }

    /// Windows of this process with that title stop taking the focus when clicked or touched
    /// (WS_EX_NOACTIVATE, like an on-screen keyboard): DCS keeps the keyboard and the joystick.
    pub fn no_activate(title: &str) {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE};
        struct Want {
            title: Vec<u16>,
            pid: u32,
        }
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
            let w = unsafe { &*(lp as *const Want) };
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(h, &mut pid) };
            if pid == w.pid {
                let mut buf = [0u16; 128];
                let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
                if n > 0 && buf[..n as usize] == w.title[..] {
                    let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) };
                    let want = ex | WS_EX_NOACTIVATE as isize;
                    if want != ex {
                        unsafe { SetWindowLongPtrW(h, GWL_EXSTYLE, want) };
                    }
                }
            }
            TRUE
        }
        let w = Want { title: title.encode_utf16().collect(), pid: std::process::id() };
        unsafe { EnumWindows(Some(each), &w as *const Want as LPARAM) };
    }
}

pub use imp::*;

/// Grabs screen areas for the Wi-Fi tablets (desktop pixels, BGRA rows top-down).
#[cfg(windows)]
pub struct ScreenGrab {
    cache: std::collections::HashMap<(i32, i32), (windows_sys::Win32::Graphics::Gdi::HDC, windows_sys::Win32::Graphics::Gdi::HBITMAP, *mut u8)>,
}

#[cfg(windows)]
impl Default for ScreenGrab {
    fn default() -> Self {
        ScreenGrab { cache: Default::default() }
    }
}

#[cfg(windows)]
impl ScreenGrab {
    pub fn capture(&mut self, x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
        use windows_sys::Win32::Graphics::Gdi::*;
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            if !self.cache.contains_key(&(w, h)) {
                let mem = CreateCompatibleDC(screen);
                let mut bi: BITMAPINFO = std::mem::zeroed();
                bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bi.bmiHeader.biWidth = w;
                bi.bmiHeader.biHeight = -h; // top-down
                bi.bmiHeader.biPlanes = 1;
                bi.bmiHeader.biBitCount = 32;
                bi.bmiHeader.biCompression = BI_RGB;
                let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
                let bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
                if mem.is_null() || bmp.is_null() || bits.is_null() {
                    ReleaseDC(std::ptr::null_mut(), screen);
                    return None;
                }
                SelectObject(mem, bmp as HGDIOBJ);
                self.cache.insert((w, h), (mem, bmp, bits as *mut u8));
            }
            let (mem, _, bits) = self.cache[&(w, h)];
            let ok = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
            ReleaseDC(std::ptr::null_mut(), screen);
            if ok == 0 {
                return None;
            }
            GdiFlush();
            Some(std::slice::from_raw_parts(bits, (w * h * 4) as usize).to_vec())
        }
    }
}

#[cfg(windows)]
impl Drop for ScreenGrab {
    fn drop(&mut self) {
        use windows_sys::Win32::Graphics::Gdi::*;
        for (_, (mem, bmp, _)) in self.cache.drain() {
            unsafe {
                DeleteObject(bmp as HGDIOBJ);
                DeleteDC(mem);
            }
        }
    }
}

/// Test pattern instead of the screen (other systems): moving bar and a frame counter.
#[cfg(not(windows))]
#[derive(Default)]
pub struct ScreenGrab {
    n: u32,
}

#[cfg(not(windows))]
impl ScreenGrab {
    pub fn capture(&mut self, x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
        self.n = self.n.wrapping_add(1);
        let bar = (self.n as i32 * 4) % w.max(1);
        let mut v = vec![0u8; (w * h * 4) as usize];
        for yy in 0..h {
            for xx in 0..w {
                let i = ((yy * w + xx) * 4) as usize;
                let on = (xx - bar).abs() < 6;
                v[i] = if on { 60 } else { ((xx + x) % 256) as u8 / 3 };
                v[i + 1] = if on { 220 } else { ((yy + y) % 256) as u8 / 3 };
                v[i + 2] = if on { 150 } else { 30 };
                v[i + 3] = 255;
            }
        }
        Some(v)
    }
}
