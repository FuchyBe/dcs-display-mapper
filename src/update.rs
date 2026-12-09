//! Optional automatic update (off by default). When the pilot turns it on, DDM asks GitHub once at
//! start-up for the latest release; nothing else goes on the network. Installing downloads the
//! exe, checks its SHA-256 against the one GitHub publishes, keeps the old exe beside it and
//! starts the new one.

use std::io::Read;
use std::path::{Path, PathBuf};

pub const RELEASES_PAGE: &str = "https://github.com/FuchyBe/dcs-display-mapper/releases";
const LATEST_API: &str = "https://api.github.com/repos/FuchyBe/dcs-display-mapper/releases/latest";
const EXE_NAME: &str = "DCS-Display-Mapper.exe";
const MAX_EXE: u64 = 200 * 1024 * 1024;
const MAX_JSON: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub exe_url: String,
    /// lower-case hex, from the asset's digest or the release's SHA256SUMS.txt
    pub sha256: Option<String>,
    pub sums_url: Option<String>,
}

fn api_url() -> String {
    std::env::var("DDM_UPDATE_API").unwrap_or_else(|_| LATEST_API.to_string())
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .proxy(ureq::Proxy::try_from_env())
        .timeout_global(Some(std::time::Duration::from_secs(120)))
        .user_agent(concat!("DCS-Display-Mapper/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn get(url: &str, max: u64) -> Result<Vec<u8>, String> {
    let mut r = agent().get(url).call().map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    r.body_mut().as_reader().take(max + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() as u64 > max {
        return Err("file too big".into());
    }
    Ok(buf)
}

/// "0.6.7" / "v0.6.7" → [0, 6, 7]
pub fn parse_version(v: &str) -> Option<Vec<u32>> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let parts: Option<Vec<u32>> = v.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| !p.is_empty() && p.len() <= 4)
}

pub fn newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Reads GitHub's "latest release" answer.
pub fn parse_latest(json: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("no tag_name")?;
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    parse_version(&version).ok_or_else(|| format!("odd version {tag}"))?;
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let exe = assets.iter().find(|a| a["name"].as_str() == Some(EXE_NAME)).ok_or("no exe in the release")?;
    let exe_url = exe["browser_download_url"].as_str().ok_or("no exe url")?.to_string();
    let sha256 = exe["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|h| h.to_ascii_lowercase()).filter(|h| is_hex64(h));
    let sums_url = assets.iter().find(|a| a["name"].as_str() == Some("SHA256SUMS.txt")).and_then(|a| a["browser_download_url"].as_str()).map(String::from);
    let page = v["html_url"].as_str().unwrap_or(RELEASES_PAGE).to_string();
    Ok(Release { version, page, exe_url, sha256, sums_url })
}

fn is_hex64(h: &str) -> bool {
    h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())
}

/// The exe's line in a SHA256SUMS.txt ("<hex>  DCS-Display-Mapper.exe").
pub fn sum_for_exe(sums: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let (h, n) = (it.next()?, it.next()?);
        (n.trim_start_matches('*') == EXE_NAME && is_hex64(h)).then(|| h.to_ascii_lowercase())
    })
}

/// Asks GitHub for the latest release. Some(release) only when it is newer than `current`.
pub fn check(current: &str) -> Result<Option<Release>, String> {
    let body = get(&api_url(), MAX_JSON)?;
    let rel = parse_latest(&String::from_utf8_lossy(&body))?;
    Ok(newer(&rel.version, current).then_some(rel))
}

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the new exe into `dir` and checks its SHA-256. Refuses when GitHub gives no hash.
pub fn download(rel: &Release, dir: &Path) -> Result<PathBuf, String> {
    let want = match &rel.sha256 {
        Some(h) => h.clone(),
        None => {
            let url = rel.sums_url.as_ref().ok_or("sha_missing")?;
            sum_for_exe(&String::from_utf8_lossy(&get(url, MAX_JSON)?)).ok_or("sha_missing")?
        }
    };
    let data = get(&rel.exe_url, MAX_EXE)?;
    let got = sha256_hex(&data);
    if got != want {
        return Err("sha_mismatch".into());
    }
    if !data.starts_with(b"MZ") && cfg!(windows) {
        return Err("not a Windows program".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("DCS-Display-Mapper-{}.exe", rel.version));
    std::fs::write(&path, &data).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The previous exe kept beside the current one.
pub fn old_path(exe: &Path) -> PathBuf {
    exe.with_file_name("DCS-Display-Mapper.old.exe")
}

/// Puts `new_exe` in place of the running exe (kept as DCS-Display-Mapper.old.exe) and starts it.
/// The caller then closes the app.
pub fn install(new_exe: &Path, exe: &Path) -> Result<(), String> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("{}: {e}", exe.display()))?;
    if let Err(e) = std::fs::copy(new_exe, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("{}: {e}", exe.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(exe, std::fs::Permissions::from_mode(0o755));
    }
    if let Err(e) = std::process::Command::new(exe).spawn() {
        let _ = std::fs::remove_file(exe);
        let _ = std::fs::rename(&old, exe);
        return Err(e.to_string());
    }
    let _ = std::fs::remove_file(new_exe);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.6.10", "0.6.9"));
        assert!(newer("v0.7.0", "0.6.6"));
        assert!(!newer("0.6.6", "0.6.6"));
        assert!(!newer("0.6.5", "0.6.6"));
        assert!(!newer("0.6.5b", "0.6.4"));
        assert!(!newer("garbage", "0.6.6"));
    }

    #[test]
    fn latest_json() {
        let j = r#"{"tag_name":"v0.6.7","html_url":"https://x/r","assets":[
            {"name":"DCS-Display-Mapper.exe","browser_download_url":"https://x/e","digest":"sha256:AB01020304050607080910111213141516171819202122232425262728293031"},
            {"name":"SHA256SUMS.txt","browser_download_url":"https://x/s"}]}"#;
        let r = parse_latest(j).unwrap();
        assert_eq!(r.version, "0.6.7");
        assert_eq!(r.exe_url, "https://x/e");
        assert_eq!(r.sha256.as_deref(), Some("ab01020304050607080910111213141516171819202122232425262728293031"));
        assert_eq!(r.sums_url.as_deref(), Some("https://x/s"));
        assert!(parse_latest(r#"{"tag_name":"v0.6.7","assets":[]}"#).is_err());
        let sums = "1111111111111111111111111111111111111111111111111111111111111111  DCS-Display-Mapper-Manual-EN.pdf\nABCDEF0000000000000000000000000000000000000000000000000000000000 *DCS-Display-Mapper.exe\n";
        assert_eq!(sum_for_exe(sums).as_deref(), Some("abcdef0000000000000000000000000000000000000000000000000000000000"));
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn install_keeps_the_old_exe() {
        let d = std::env::temp_dir().join(format!("ddm-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join(EXE_NAME);
        std::fs::write(&exe, b"#!/bin/sh\nexit 0\n").unwrap();
        let new = d.join("new.exe");
        std::fs::write(&new, b"#!/bin/sh\necho new > \"$(dirname \"$0\")/ran\"\n").unwrap();
        install(&new, &exe).unwrap();
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"#!/bin/sh\nexit 0\n");
        assert!(std::fs::read_to_string(&exe).unwrap().contains("echo new"));
        assert!(!new.exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
