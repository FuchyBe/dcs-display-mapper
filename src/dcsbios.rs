//! DCS-BIOS input: plain text lines "CONTROL VALUE\n" sent by UDP to 127.0.0.1:7778, the port
//! DCS-BIOS listens on inside DCS. Nothing is read back.

use std::net::UdpSocket;
use std::path::Path;

pub struct Sender {
    sock: Option<UdpSocket>,
    to: String,
}

impl Default for Sender {
    fn default() -> Self {
        Self::new()
    }
}

impl Sender {
    pub fn new() -> Sender {
        let to = std::env::var("DDM_DCSBIOS_ADDR").unwrap_or_else(|_| "127.0.0.1:7778".into());
        Sender { sock: UdpSocket::bind("127.0.0.1:0").ok(), to }
    }

    pub fn send(&self, line: &str) {
        if let Some(s) = &self.sock {
            let _ = s.send_to(format!("{line}\n").as_bytes(), &self.to);
        }
    }
}

/// DCS-BIOS is installed in this Saved Games folder and hooked into Export.lua.
pub fn installed(saved: &Path) -> bool {
    let dir = saved.join("Scripts").join("DCS-BIOS");
    let export = std::fs::read_to_string(saved.join("Scripts").join("Export.lua")).unwrap_or_default();
    dir.is_dir() && export.to_ascii_lowercase().contains("dcs-bios")
}

#[cfg(test)]
mod tests {
    #[test]
    fn sends_lines_and_detects_install() {
        let rx = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        rx.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let s = super::Sender { sock: std::net::UdpSocket::bind("127.0.0.1:0").ok(), to: rx.local_addr().unwrap().to_string() };
        s.send("MFD_L_14 1");
        let mut buf = [0u8; 64];
        let n = rx.recv(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"MFD_L_14 1\n");
        let d = std::env::temp_dir().join(format!("ddm-bios-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Scripts/DCS-BIOS")).unwrap();
        assert!(!super::installed(&d));
        std::fs::write(d.join("Scripts/Export.lua"), "dofile(lfs.writedir()..[[Scripts\\DCS-BIOS\\BIOS.lua]])").unwrap();
        assert!(super::installed(&d));
        let _ = std::fs::remove_dir_all(d);
    }
}
