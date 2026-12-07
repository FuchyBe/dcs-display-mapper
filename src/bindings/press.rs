//! "Press a button on the device": tells which plugged-in game controller (DirectInput instance GUID) was used.

use super::Device;
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

/// Seconds the user has to press a button.
pub const WAIT_S: u64 = 20;

/// Starts listening in the background; the receiver gets the GUID of the first device whose
/// button goes down, or an error key. `hwnd`: the app window (DirectInput cooperative level).
pub fn listen(devices: Vec<Device>, hwnd: isize) -> Receiver<Result<String, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        // test hook: DDM_FAKE_PRESS="{GUID}" answers after 1.5 s
        if let Ok(g) = std::env::var("DDM_FAKE_PRESS") {
            std::thread::sleep(Duration::from_millis(1500));
            let _ = tx.send(Ok(g.to_uppercase()));
            return;
        }
        #[cfg(windows)]
        let r = win::wait_press(&devices, hwnd);
        #[cfg(not(windows))]
        let r = {
            let _ = (&devices, hwnd);
            Err("err_press_unsupported".to_string())
        };
        let _ = tx.send(r);
    });
    rx
}

/// Handle of the app window, taken on the UI thread when the user clicks.
pub fn app_window() -> isize {
    #[cfg(windows)]
    unsafe {
        return windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() as isize;
    }
    #[allow(unreachable_code)]
    0
}

pub fn parse_guid(s: &str) -> Option<[u8; 16]> {
    let h: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if h.len() != 32 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    let mut g = [0u8; 16];
    // d1 (4 bytes LE), d2 (2 LE), d3 (2 LE), d4 (8 bytes as is)
    for (k, i) in [(3, 0), (2, 2), (1, 4), (0, 6)] {
        g[k] = b(i)?;
    }
    for (k, i) in [(5, 8), (4, 10), (7, 12), (6, 14)] {
        g[k] = b(i)?;
    }
    for j in 0..8 {
        g[8 + j] = b(16 + 2 * j)?;
    }
    Some(g)
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{DirectInput8Create, DIDATAFORMAT, DIDFT_ANYINSTANCE, DIDFT_BUTTON, DIOBJECTDATAFORMAT, DISCL_BACKGROUND, DISCL_NONEXCLUSIVE};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

    const IID_IDIRECTINPUT8W: GUID = GUID::from_u128(0xbf798031_483a_4da2_aa99_5d64ed369700);
    const DIDFT_OPTIONAL: u32 = 0x8000_0000;
    const NBUT: usize = 128;

    type Fp = usize;
    #[repr(C)]
    struct DiVtbl {
        qi: Fp,
        add_ref: Fp,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        create_device: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void, *mut c_void) -> HRESULT,
    }
    #[repr(C)]
    struct DevVtbl {
        qi: Fp,
        add_ref: Fp,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_capabilities: Fp,
        enum_objects: Fp,
        get_property: Fp,
        set_property: Fp,
        acquire: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        unacquire: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        get_device_state: unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> HRESULT,
        get_device_data: Fp,
        set_data_format: unsafe extern "system" fn(*mut c_void, *const DIDATAFORMAT) -> HRESULT,
        set_event_notification: Fp,
        set_cooperative_level: unsafe extern "system" fn(*mut c_void, isize, u32) -> HRESULT,
        get_object_info: Fp,
        get_device_info: Fp,
        run_control_panel: Fp,
        initialize: Fp,
        create_effect: Fp,
        enum_effects: Fp,
        get_effect_info: Fp,
        get_ff_state: Fp,
        send_ff_command: Fp,
        enum_created_effects: Fp,
        escape: Fp,
        poll: unsafe extern "system" fn(*mut c_void) -> HRESULT,
    }

    unsafe fn vt<T>(p: *mut c_void) -> &'static T {
        &**(p as *mut *const T)
    }

    pub fn wait_press(devices: &[Device], hwnd: isize) -> Result<String, String> {
        unsafe {
            let mut di: *mut c_void = std::ptr::null_mut();
            if DirectInput8Create(GetModuleHandleW(std::ptr::null()), 0x0800, &IID_IDIRECTINPUT8W, &mut di, std::ptr::null_mut()) < 0 || di.is_null() {
                return Err("err_press_dinput".into());
            }
            // data format: 128 buttons only, one byte each
            let mut objs: Vec<DIOBJECTDATAFORMAT> = (0..NBUT).map(|i| DIOBJECTDATAFORMAT { pguid: std::ptr::null(), dwOfs: i as u32, dwType: DIDFT_BUTTON | DIDFT_ANYINSTANCE | DIDFT_OPTIONAL, dwFlags: 0 }).collect();
            let fmt = DIDATAFORMAT {
                dwSize: std::mem::size_of::<DIDATAFORMAT>() as u32,
                dwObjSize: std::mem::size_of::<DIOBJECTDATAFORMAT>() as u32,
                dwFlags: 0,
                dwDataSize: NBUT as u32,
                dwNumObjs: NBUT as u32,
                rgodf: objs.as_mut_ptr(),
            };
            let mut opened: Vec<(String, *mut c_void, [u8; NBUT])> = vec![];
            for d in devices {
                let Some(g) = parse_guid(&d.guid) else { continue };
                let guid: GUID = std::mem::transmute(g);
                let mut dev: *mut c_void = std::ptr::null_mut();
                if (vt::<DiVtbl>(di).create_device)(di, &guid, &mut dev, std::ptr::null_mut()) < 0 || dev.is_null() {
                    continue;
                }
                let v = vt::<DevVtbl>(dev);
                if (v.set_data_format)(dev, &fmt) < 0 {
                    (v.release)(dev);
                    continue;
                }
                let _ = (v.set_cooperative_level)(dev, hwnd, DISCL_BACKGROUND | DISCL_NONEXCLUSIVE);
                let _ = (v.acquire)(dev);
                let mut st = [0u8; NBUT];
                let _ = (v.poll)(dev);
                let _ = (v.get_device_state)(dev, NBUT as u32, st.as_mut_ptr() as *mut c_void);
                opened.push((d.guid.to_uppercase(), dev, st));
            }
            let mut res = Err("err_press_timeout".to_string());
            if opened.is_empty() {
                res = Err("err_press_none".into());
            } else {
                let t0 = std::time::Instant::now();
                'outer: while t0.elapsed().as_secs() < WAIT_S {
                    for (g, dev, base) in opened.iter_mut() {
                        let v = vt::<DevVtbl>(*dev);
                        let _ = (v.poll)(*dev);
                        let mut st = [0u8; NBUT];
                        if (v.get_device_state)(*dev, NBUT as u32, st.as_mut_ptr() as *mut c_void) < 0 {
                            let _ = (v.acquire)(*dev);
                            continue;
                        }
                        if st.iter().zip(base.iter()).any(|(a, b)| a & 0x80 != 0 && b & 0x80 == 0) {
                            res = Ok(g.clone());
                            break 'outer;
                        }
                        *base = st;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            for (_, dev, _) in opened {
                let v = vt::<DevVtbl>(dev);
                let _ = (v.unacquire)(dev);
                (v.release)(dev);
            }
            (vt::<DiVtbl>(di).release)(di);
            res
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guid_round_trip() {
        let s = "{D2BB0F40-0E54-11E9-8001-444553540000}";
        let g = parse_guid(s).unwrap();
        assert_eq!(crate::bindings::devices::guid_string(&g), s);
        assert!(parse_guid("{bad}").is_none());
    }
}
