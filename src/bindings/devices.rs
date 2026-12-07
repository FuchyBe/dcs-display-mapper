//! Game controllers currently plugged in, with the DirectInput instance GUID DCS uses in its file names.

use super::Device;

/// Test hook: `DDM_FAKE_JOYSTICKS='[{"name":"Throttle - HOTAS Warthog","guid":"{...}"}]'`.
pub fn connected() -> Vec<Device> {
    if let Ok(s) = std::env::var("DDM_FAKE_JOYSTICKS") {
        return serde_json::from_str::<Vec<Device>>(&s).unwrap_or_default().into_iter().map(|mut d| {
            d.guid = d.guid.to_uppercase();
            d
        }).collect();
    }
    #[cfg(windows)]
    let v = win::enumerate();
    #[cfg(not(windows))]
    let v = Vec::new();
    v
}

pub fn guid_string(g: &[u8; 16]) -> String {
    // GUID layout: u32 LE, u16 LE, u16 LE, 8 bytes
    let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let d2 = u16::from_le_bytes([g[4], g[5]]);
    let d3 = u16::from_le_bytes([g[6], g[7]]);
    format!("{{{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}", g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15])
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use windows_sys::core::{BOOL, GUID, HRESULT};
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{DirectInput8Create, DI8DEVCLASS_GAMECTRL, DIDEVICEINSTANCEW, DIEDFL_ATTACHEDONLY};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

    const IID_IDIRECTINPUT8W: GUID = GUID::from_u128(0xbf798031_483a_4da2_aa99_5d64ed369700);

    #[repr(C)]
    struct Vtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        create_device: usize,
        enum_devices: unsafe extern "system" fn(*mut c_void, u32, Option<unsafe extern "system" fn(*mut DIDEVICEINSTANCEW, *mut c_void) -> BOOL>, *mut c_void, u32) -> HRESULT,
    }

    unsafe extern "system" fn cb(di: *mut DIDEVICEINSTANCEW, pv: *mut c_void) -> BOOL {
        let out = &mut *(pv as *mut Vec<Device>);
        let d = &*di;
        let name_len = d.tszInstanceName.iter().position(|&c| c == 0).unwrap_or(d.tszInstanceName.len());
        let prod_len = d.tszProductName.iter().position(|&c| c == 0).unwrap_or(d.tszProductName.len());
        let g: [u8; 16] = std::mem::transmute(d.guidInstance);
        out.push(Device { name: String::from_utf16_lossy(&d.tszInstanceName[..name_len]), guid: guid_string(&g), product: String::from_utf16_lossy(&d.tszProductName[..prod_len]) });
        1 // DIENUM_CONTINUE
    }

    pub fn enumerate() -> Vec<Device> {
        let mut out: Vec<Device> = vec![];
        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let mut di: *mut c_void = std::ptr::null_mut();
            if DirectInput8Create(hinst, 0x0800, &IID_IDIRECTINPUT8W, &mut di, std::ptr::null_mut()) < 0 || di.is_null() {
                return out;
            }
            let vt = &**(di as *mut *const Vtbl);
            (vt.enum_devices)(di, DI8DEVCLASS_GAMECTRL, Some(cb), &mut out as *mut _ as *mut c_void, DIEDFL_ATTACHEDONLY);
            (vt.release)(di);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn guid_format() {
        let g = [0x40, 0x0f, 0xbb, 0xd2, 0x54, 0x0e, 0xe9, 0x11, 0x80, 0x01, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00];
        assert_eq!(super::guid_string(&g), "{D2BB0F40-0E54-11E9-8001-444553540000}");
    }
}
