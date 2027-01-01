//! Advanced exports, step 1: read-only scan. Lists, per installed aircraft, the cockpit indicators
//! declared in `device_init.lua` and whether each one can already be exported (its script calls
//! `try_find_assigned_viewport`) or would need a patch (RWR, DED, IFEI…). Nothing is modified;
//! the report is what the pilot sends back so the patching step can be built on real installs.

use crate::dcs;
use regex::Regex;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// already exportable: the viewport names its script asks for
    Exported(Vec<String>),
    /// readable script, no export call: a patch would make it exportable
    Candidate,
    /// the script is compiled or encrypted: cannot be checked or patched
    Compiled,
    /// the script file is missing
    Missing,
}

#[derive(Clone, Debug)]
pub struct Indicator {
    /// short name from the script path, e.g. "EKRAN"
    pub short: String,
    pub class: String,
    /// path from the module's Cockpit/Scripts folder
    pub rel: String,
    pub status: Status,
    pub hud: bool,
    /// drawn in DCS's HUD-only view (Alt+F1): its script lists render_purpose.HUD_ONLY_VIEW
    pub hud_view: bool,
    /// the script mentions Helios, DCS-ExportScripts or DDM: already changed by a tool
    pub patched_by: Option<String>,
    /// width/height from update_screenspace_diplacement, when written as a number
    pub aspect: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct ModuleScan {
    pub id: String,
    pub name: String,
    pub source: String,
    pub folder: PathBuf,
    /// None: no device_init.lua; Some(false): compiled/encrypted
    pub device_init_readable: Option<bool>,
    pub indicators: Vec<Indicator>,
    /// declarations DDM could not follow (built in a loop or a helper)
    pub indirect: usize,
    /// a few declaration lines DDM could not follow, for the report
    pub samples: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub dcs_version: String,
    pub install: String,
    pub modules: Vec<ModuleScan>,
}

impl Scan {
    /// indicators drawn in the HUD-only view (Alt+F1)
    pub fn hud_view(&self) -> usize {
        self.modules.iter().flat_map(|m| &m.indicators).filter(|i| i.hud_view).count()
    }

    pub fn candidates(&self) -> usize {
        self.modules.iter().flat_map(|m| &m.indicators).filter(|i| i.status == Status::Candidate && !i.hud).count()
    }
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}
static RE_IND: OnceLock<Regex> = OnceLock::new();
static RE_INDIRECT: OnceLock<Regex> = OnceLock::new();
static RE_VERSION: OnceLock<Regex> = OnceLock::new();

/// Not displays: debug output, arcade overlays, padlock, cockpit helpers.
fn not_a_display(class: &str, rel: &str) -> bool {
    let s = format!("{class} {rel}").to_ascii_lowercase();
    ["cameras/", "_cam_", "dbg", "debug", "arcade", "padlock", "controlsindicator", "caution_lights", "cautionlights", "kneeboard", "radar_simple", "pilot_names", "imitator"].iter().any(|k| s.contains(k))
}

/// Short name from the script path: folder, plus the file's own part when it says more
/// ("MFCD/indicator/MFCD_left_init.lua" → "MFCD_LEFT", "UHF_Radio/indicator/preset_channel_init.lua"
/// → "UHF_RADIO_PRESET_CHANNEL", "EKRAN/Indicator/EKRAN_init.lua" → "EKRAN").
fn short_name(rel: &str) -> String {
    let up = |x: &str| x.to_ascii_uppercase().replace(['-', ' '], "_");
    let parts: Vec<&str> = rel.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let first = up(parts.first().copied().unwrap_or(rel));
    let mut file = up(parts.last().copied().unwrap_or(rel).trim_end_matches(".lua"));
    for suf in ["_INIT", "_PAGE"] {
        if let Some(f) = file.strip_suffix(suf) {
            file = f.to_string();
        }
    }
    if let Some(f) = file.strip_prefix("INIT_") {
        file = f.to_string();
    }
    if parts.len() < 2 || first == "INDICATOR" {
        return file;
    }
    let bake = parts.iter().any(|p| p.eq_ignore_ascii_case("bake"));
    let file = file.strip_prefix(&format!("{first}_")).map(String::from).unwrap_or(file);
    let mut out = first.clone();
    if bake {
        out.push_str("_BAKE");
    }
    if !(file.is_empty() || file == first || file == "INIT" || file == "INDICATOR") {
        out = format!("{out}_{file}");
    }
    out
}

/// The indicators a device_init.lua declares (class, path from Cockpit/Scripts) and how many
/// declarations it builds in a way DDM cannot follow.
pub fn parse_device_init(text: &str) -> (Vec<(String, String, bool)>, usize) {
    let s = dcs::strip_lua_comments(text);
    let ind = re(
        &RE_IND,
        r#"indicators\s*\[\s*#indicators\s*\+\s*1\s*\]\s*=\s*\{\s*["']([^"']+)["']\s*,\s*([A-Za-z_][\w.]*?script_path)\s*\.\.\s*["']([^"']+)["']\s*,(?:[^,{}]*?(,\s*[\{A-Za-z_]))?"#,
    );
    let mut out = vec![];
    for c in ind.captures_iter(&s) {
        if c[2].ends_with("common_script_path") {
            continue; // common scripts (padlock…) belong to no aircraft
        }
        out.push((c[1].to_string(), c[3].to_string(), c.get(4).is_some()));
    }
    let all = re(&RE_INDIRECT, r"indicators\s*\[\s*#indicators\s*\+\s*1\s*\]\s*=").find_iter(&s).count();
    let common = s.matches("common_script_path").count();
    (out.clone(), all.saturating_sub(out.len() + common.min(all)))
}

static RE_DOFILE: OnceLock<Regex> = OnceLock::new();

/// Text of a script and of the scripts it pulls in with dofile(LockOn_Options.script_path.."…"),
/// up to 3 levels. None when the script itself is missing; Err when it is compiled.
fn script_with_includes(path: &Path, scripts: &Path) -> Option<Result<String, ()>> {
    let b = fs::read(path).ok()?;
    if dcs::is_compiled_lua(&b) {
        return Some(Err(()));
    }
    let inc = re(&RE_DOFILE, r#"(?:dofile|loadfile)\s*\(\s*LockOn_Options\.script_path\s*\.\.\s*["']([^"']+)["']"#);
    let mut text = dcs::strip_lua_comments(&String::from_utf8_lossy(&b));
    let mut todo: Vec<(String, u8)> = inc.captures_iter(&text).map(|c| (c[1].to_string(), 1)).collect();
    let mut seen = vec![];
    while let Some((rel, depth)) = todo.pop() {
        if depth > 3 || seen.contains(&rel) || seen.len() > 40 {
            continue;
        }
        seen.push(rel.clone());
        let Ok(b) = fs::read(scripts.join(rel.trim_start_matches(['/', '\\']))) else { continue };
        if dcs::is_compiled_lua(&b) {
            continue;
        }
        let t = dcs::strip_lua_comments(&String::from_utf8_lossy(&b));
        todo.extend(inc.captures_iter(&t).map(|c| (c[1].to_string(), depth + 1)));
        text.push('\n');
        text.push_str(&t);
    }
    Some(Ok(text))
}

/// Viewport names asked for by any readable script in the indicator's top folder (an indicator
/// is often exported from a sibling file, e.g. ABRIS/BAKE/init.lua).
fn folder_calls(scripts: &Path, rel: &str) -> Vec<String> {
    let Some(dir) = Path::new(rel).parent().filter(|d| !d.as_os_str().is_empty()) else { return vec![] };
    let mut files = vec![];
    walk(&scripts.join(dir), &mut files, 0);
    let mut out: Vec<String> = vec![];
    for f in files.iter().take(300) {
        let Ok(b) = fs::read(f) else { continue };
        if dcs::is_compiled_lua(&b) {
            continue;
        }
        for n in dcs::viewport_calls(&dcs::strip_lua_comments(&String::from_utf8_lossy(&b))) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

/// A script declared through another *script_path variable: the file under the module folder
/// whose path ends with `rel`.
fn find_under(module: &Path, rel: &str) -> Option<PathBuf> {
    let mut files = vec![];
    walk(&module.join("Cockpit"), &mut files, 0);
    let want = rel.replace('\\', "/").to_ascii_lowercase();
    files.into_iter().find(|f| f.to_string_lossy().replace('\\', "/").to_ascii_lowercase().ends_with(&format!("/{want}")))
}

fn walk(d: &Path, out: &mut Vec<PathBuf>, depth: u8) {
    let Ok(rd) = fs::read_dir(d) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && depth < 6 {
            walk(&p, out, depth + 1);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lua")) {
            out.push(p);
        }
    }
}

fn decls_rel(text: &str) -> Vec<String> {
    parse_device_init(text).0.into_iter().map(|d| d.1).collect()
}

struct Checked {
    status: Status,
    patched_by: Option<String>,
    aspect: Option<f32>,
    hud_view: bool,
}

fn check_script(path: &Path, scripts: &Path, rel: &str) -> Checked {
    let bare = |status| Checked { status, patched_by: None, aspect: None, hud_view: false };
    let text = match script_with_includes(path, scripts) {
        None => return bare(Status::Missing),
        Some(Err(())) => return bare(Status::Compiled),
        Some(Ok(t)) => t,
    };
    let hud_view = dcs::strip_lua_comments(&text).contains("render_purpose.HUD_ONLY_VIEW");
    let raw = String::from_utf8_lossy(&fs::read(path).unwrap_or_default()).into_owned();
    let patched = ["DDM-ADVANCED", "Helios", "DCS-ExportScript", "ExportScript", "Capt Zeen"].iter().find(|k| raw.contains(*k)).map(|k| k.to_string());
    let shape = text.split("update_screenspace_diplacement").nth(1).and_then(|rest| rest.trim_start().strip_prefix('(')).and_then(|rest| crate::aspects::from_script_call(rest.split(')').next().unwrap_or("")));
    let st = if text.contains("try_find_assigned_viewport") {
        Status::Exported(dcs::viewport_calls(&text))
    } else {
        let sib = folder_calls(scripts, rel);
        if sib.is_empty() { Status::Candidate } else { Status::Exported(sib) }
    };
    Checked { status: st, patched_by: patched, aspect: shape, hud_view }
}

pub fn scan_module(dir: &Path, base: &dcs::Module) -> ModuleScan {
    let scripts = dir.join("Cockpit").join("Scripts");
    let mut m = ModuleScan { id: base.id.clone(), name: base.name.clone(), source: base.source.clone(), folder: dir.to_path_buf(), device_init_readable: None, indicators: vec![], indirect: 0, samples: vec![] };
    let Ok(b) = fs::read(scripts.join("device_init.lua")) else { return m };
    if dcs::is_compiled_lua(&b) {
        m.device_init_readable = Some(false);
        return m;
    }
    m.device_init_readable = Some(true);
    let (decls, indirect) = parse_device_init(&String::from_utf8_lossy(&b));
    m.indirect = indirect;
    let text = String::from_utf8_lossy(&b).into_owned();
    let found: Vec<String> = decls_rel(&text);
    m.samples = dcs::strip_lua_comments(&text)
        .lines()
        .map(str::trim)
        .filter(|l| l.contains("indicators") && l.contains('=') && !found.iter().any(|f| l.contains(f.as_str())))
        .take(4)
        .map(|l| l.chars().take(160).collect())
        .collect();
    for (class, rel, geometry) in decls {
        if not_a_display(&class, &rel) {
            continue;
        }
        let rel_clean = rel.trim_start_matches(['/', '\\']).to_string();
        let mut c = check_script(&scripts.join(&rel_clean), &scripts, &rel_clean);
        if c.status == Status::Missing {
            if let Some(found) = find_under(dir, &rel_clean) {
                let base = found.to_string_lossy();
                let root = PathBuf::from(&base[..base.len() - rel_clean.len()]);
                c = check_script(&found, &root, &rel_clean);
            }
        }
        // without a screen geometry an indicator has no picture of its own, unless DCS draws it
        // in the HUD-only view
        if !geometry && !c.hud_view {
            continue;
        }
        let Checked { status, patched_by, aspect, hud_view } = c;
        let short = short_name(&rel_clean);
        let hud = short.contains("HUD") || class.to_ascii_uppercase().contains("HUD");
        if !m.indicators.iter().any(|i| i.rel == rel_clean) {
            m.indicators.push(Indicator { short, class, rel: rel_clean, status, hud, hud_view, patched_by, aspect });
        }
    }
    m
}

fn dcs_version(install: &Path) -> String {
    let s = fs::read_to_string(install.join("autoupdate.cfg")).unwrap_or_default();
    re(&RE_VERSION, r#""version"\s*:\s*"([^"]+)""#).captures(&s).map(|c| c[1].to_string()).unwrap_or_else(|| "?".into())
}

/// Scans every installed aircraft (same folders as the display scan).
pub fn scan(install: &Path, saved: &Path) -> Scan {
    let mut out = Scan { dcs_version: dcs_version(install), install: install.display().to_string(), modules: vec![] };
    let mut roots: Vec<(PathBuf, &str)> = vec![(install.join("Mods").join("aircraft"), "Mods"), (install.join("CoreMods").join("aircraft"), "CoreMods")];
    if !saved.as_os_str().is_empty() {
        roots.push((saved.join("Mods").join("aircraft"), "Saved Games"));
    }
    for (r, src) in roots {
        let Ok(rd) = fs::read_dir(&r) else { continue };
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let base = dcs::scan_module(&d, src);
            let m = scan_module(&d, &base);
            if m.device_init_readable.is_some() {
                out.modules.push(m);
            }
        }
    }
    out.modules.sort_by_key(|m| m.name.to_lowercase());
    out
}

/// Hides the Windows user name in paths.
fn anon(s: &str) -> String {
    let re = Regex::new(r"(?i)([A-Z]:[\\/]Users[\\/])[^\\/]+").unwrap();
    let s = re.replace_all(s, "${1}<user>").into_owned();
    Regex::new(r"/home/[^/]+").unwrap().replace_all(&s, "/home/<user>").into_owned()
}

/// Plain-text report to send to the developer.
pub fn report(scan: &Scan, stamp: &str) -> String {
    let mut r = String::new();
    let _ = writeln!(r, "DCS Display Mapper {} - advanced exports scan (read only, nothing modified)", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(r, "Date: {stamp}");
    let _ = writeln!(r, "DCS version: {}", scan.dcs_version);
    let _ = writeln!(r, "Install: {}", anon(&scan.install));
    let _ = writeln!(r, "Aircraft scanned: {}   Candidate displays (not HUD): {}   Drawn in the HUD-only view (Alt+F1): {}", scan.modules.len(), scan.candidates(), scan.hud_view());
    let _ = writeln!(r);
    for m in &scan.modules {
        let _ = writeln!(r, "== {} [{}] ({})", m.name, m.id, m.source);
        match m.device_init_readable {
            Some(false) => {
                let _ = writeln!(r, "   device_init.lua compiled or encrypted: cannot be read");
                continue;
            }
            None => continue,
            Some(true) => {}
        }
        if m.indicators.is_empty() {
            let _ = writeln!(r, "   no cockpit indicator found");
        }
        for i in &m.indicators {
            let st = match &i.status {
                Status::Exported(n) if n.is_empty() => "EXPORTED (name computed in the script)".to_string(),
                Status::Exported(n) => format!("EXPORTED as {}", n.join(", ")),
                Status::Candidate => "CANDIDATE".to_string(),
                Status::Compiled => "COMPILED (cannot be read or patched)".to_string(),
                Status::Missing => "SCRIPT MISSING".to_string(),
            };
            let mut flags = vec![];
            if i.hud {
                flags.push("HUD".to_string());
            }
            if i.hud_view {
                flags.push("HUD-only view (Alt+F1)".to_string());
            }
            if let Some(p) = &i.patched_by {
                flags.push(format!("changed by {p}"));
            }
            if let Some(a) = i.aspect {
                flags.push(format!("shape {}", crate::aspects::ratio_text(a)));
            }
            let f = if flags.is_empty() { String::new() } else { format!("  [{}]", flags.join(", ")) };
            let _ = writeln!(r, "   {:<26} {:<50} {}{}  ({})", i.short, i.rel, st, f, i.class);
        }
        if m.indirect > 0 {
            let _ = writeln!(r, "   + {} indicator(s) declared in a way DDM cannot follow", m.indirect);
        }
        if m.indirect > 0 || m.indicators.is_empty() {
            for l in &m.samples {
                let _ = writeln!(r, "     > {l}");
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE_INIT: &str = r#"
indicators = {}
indicators[#indicators + 1] = {"Ka50::ccDbg_output", LockOn_Options.script_path.."DBG/DBG_init.lua", devices.DBG_OUTPUT, {{"HUD-CENTER"}}}
indicators[#indicators + 1] = {"Ka50::ccHUD"       , LockOn_Options.script_path.."HUD/HUD_init.lua", devices.HUD, {{"HUD-CENTER", "HUD-DOWN"}}}
indicators[#indicators + 1] = {"Ka50::ccSHKVAL_V"  , LockOn_Options.script_path.."SHKVAL/SHKVAL_init.lua", devices.SHKVAL, {{"SHKVAL-CENTER"},{},tv_map_render_id[1]}}
indicators[#indicators + 1] = {"ccEkranIndicator"  , LockOn_Options.script_path.."EKRAN/Indicator/EKRAN_init.lua", devices.EKRAN_32_03, {{"EKRAN-CENTER", "EKRAN-DOWN"},{sz_l = -0.0005}}}
indicators[#indicators + 1] = {"Ka50::ccControlsIndicator", LockOn_Options.script_path.."ControlsIndicator/ControlsIndicator.lua", devices.AUTOPILOT}
-- indicators[#indicators + 1] = {"ccOld", LockOn_Options.script_path.."OLD/OLD_init.lua", devices.OLD, {{"X"}}}
	indicators[#indicators + 1] = {"ccPadlock", LockOn_Options.common_script_path.."PADLOCK/PADLOCK_indicator.lua", devices.PADLOCK}
for i = 1, 2 do indicators[#indicators + 1] = inds[i] end
indicators[#indicators + 1] = {"ccMFCD", -- class
    LockOn_Options.script_path.."MFCD/indicator/MFCD_left_init.lua", -- script
    devices.MFCD_LEFT, -- device
    {{"PNT_MFCD_L_CENTER", "PNT_MFCD_L_DOWN"}, {sx_l = 0}}}
indicators[#indicators + 1] = {"ccABRIS", LockOn_Options.script_path.."ABRIS/ABRIS_init.lua", devices.ABRIS, {{"ABRIS-CENTER"}}}
indicators[#indicators + 1] = {"CH47::ccCDU", prerequisite1_cpt_script_path .. "CDU/indicator/CDU_init_left.lua",  devices.CDU_LEFT,  CDU_geometry_left}
indicators[#indicators + 1] = {"AH64::ccEUFD", LockOn_Options.script_path.."Displays/EUFD/EUFD_plt_init.lua", devices.EUFD, {{"EUFD"}}}
indicators[#indicators + 1] = {"ccGunsight", LockOn_Options.script_path.."Gunsight/Sight_init.lua", devices.SIGHT}
indicators[#indicators + 1] = {"AH64::ccTADS_CAM", LockOn_Options.script_path.."Cameras/TADS/TADS_CAM_init.lua", devices.TADS, {{"X"}}}
"#;

    #[test]
    fn device_init_and_scripts() {
        let (decls, indirect) = parse_device_init(DEVICE_INIT);
        let rels: Vec<&str> = decls.iter().map(|d| d.1.as_str()).collect();
        assert_eq!(rels, vec!["DBG/DBG_init.lua", "HUD/HUD_init.lua", "SHKVAL/SHKVAL_init.lua", "EKRAN/Indicator/EKRAN_init.lua", "ControlsIndicator/ControlsIndicator.lua", "MFCD/indicator/MFCD_left_init.lua", "ABRIS/ABRIS_init.lua", "CDU/indicator/CDU_init_left.lua", "Displays/EUFD/EUFD_plt_init.lua", "Gunsight/Sight_init.lua", "Cameras/TADS/TADS_CAM_init.lua"]);
        assert!(decls[7].2, "geometry given as a variable");
        assert!(decls[5].2, "multi-line declaration keeps its geometry");
        assert!(!decls[4].2, "no geometry");
        assert_eq!(indirect, 1);
        assert_eq!(short_name("EKRAN/Indicator/EKRAN_init.lua"), "EKRAN");
        assert_eq!(short_name("indicator/IFEI_init.lua"), "IFEI");
        assert_eq!(short_name("MFCD/indicator/MFCD_left_init.lua"), "MFCD_LEFT");
        assert_eq!(short_name("UHF_Radio/indicator/preset_channel_init.lua"), "UHF_RADIO_PRESET_CHANNEL");
        assert_eq!(short_name("MFCD/indicator/BAKE/left.lua"), "MFCD_BAKE_LEFT");
        assert_eq!(short_name("ABRIS/BAKE/init.lua"), "ABRIS_BAKE");
        assert_eq!(short_name("HUD/Indicator/init.lua"), "HUD");
        assert_eq!(short_name("UFCP/Indicator/init_sm.lua"), "UFCP_SM");

        let d = std::env::temp_dir().join(format!("ddm-adv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let s = d.join("Mods/aircraft/Ka-50/Cockpit/Scripts");
        for (p, body) in [
            ("device_init.lua", DEVICE_INIT.as_bytes().to_vec()),
            ("SHKVAL/SHKVAL_init.lua", b"update_screenspace_diplacement(115/78,true)\ntry_find_assigned_viewport(\"Shkval\")\n".to_vec()),
            ("EKRAN/Indicator/EKRAN_init.lua", b"dofile(LockOn_Options.common_script_path..\"devices_defs.lua\")\n".to_vec()),
            ("HUD/HUD_init.lua", b"-- exported by Helios\ntry_find_assigned_viewport(\"KA50_HUD\")\npurposes = {render_purpose.GENERAL, render_purpose.HUD_ONLY_VIEW}\n".to_vec()),
            ("ControlsIndicator/ControlsIndicator.lua", b"-- purposes = {render_purpose.HUD_ONLY_VIEW}\nlocal a = 1\n".to_vec()),
            ("Gunsight/Sight_init.lua", b"purposes = {render_purpose.HUD_ONLY_VIEW}\n".to_vec()),
            ("MFCD/indicator/MFCD_left_init.lua", b"dofile(LockOn_Options.script_path..\"MFCD/indicator/MFCD_common.lua\")\n".to_vec()),
            ("MFCD/indicator/MFCD_common.lua", b"dofile(LockOn_Options.script_path..\"MFCD/indicator/MFCD_viewport.lua\")\n".to_vec()),
            ("MFCD/indicator/MFCD_viewport.lua", b"try_find_assigned_viewport(\"LEFT_MFCD\")\n".to_vec()),
            ("ABRIS/ABRIS_init.lua", b"local x = 1\n".to_vec()),
            ("ABRIS/BAKE/init.lua", b"try_find_assigned_viewport(\"ABRIS\", \"RIGHT_MFCD\")\n".to_vec()),
            ("Displays/EUFD/EUFD_plt_init.lua", b"local page = 1\n".to_vec()),
            ("Displays/MFD/MFD_init.lua", b"try_find_assigned_viewport(\"LEFT_MFCD\")\n".to_vec()),
            ("../../../CH-47F_shared/Cockpit/Scripts/CDU/indicator/CDU_init_left.lua", b"x = 1\n".to_vec()),
        ] {
            let f = s.join(p);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, body).unwrap();
        }
        let sc = scan(&d, Path::new(""));
        assert_eq!(sc.modules.len(), 1);
        let m = &sc.modules[0];
        let get = |n: &str| m.indicators.iter().find(|i| i.short == n).unwrap();
        assert!(m.indicators.iter().all(|i| i.short != "DBG" && i.short != "CONTROLSINDICATOR"));
        assert_eq!(get("SHKVAL").status, Status::Exported(vec!["Shkval".into()]));
        assert!((get("SHKVAL").aspect.unwrap() - 1.474).abs() < 0.01);
        assert_eq!(get("EKRAN").status, Status::Candidate);
        assert!(get("HUD").hud && get("HUD").patched_by.as_deref() == Some("Helios"));
        assert!(get("HUD").hud_view && !get("SHKVAL").hud_view);
        // no screen geometry, but drawn in the HUD-only view: listed, and still a candidate
        assert!(get("GUNSIGHT_SIGHT").hud_view && get("GUNSIGHT_SIGHT").status == Status::Candidate);
        assert_eq!(sc.hud_view(), 2, "a commented-out purpose does not count");
        assert_eq!(get("MFCD_LEFT").status, Status::Exported(vec!["LEFT_MFCD".into()]), "followed through two dofile");
        assert_eq!(get("ABRIS").status, Status::Exported(vec!["ABRIS".into(), "RIGHT_MFCD".into()]), "exported by a sibling file");
        assert_eq!(get("DISPLAYS_EUFD_PLT").status, Status::Candidate, "a sibling folder does not count");
        assert!(m.indicators.iter().all(|i| !i.short.starts_with("CAMERAS")));
        assert_eq!(sc.candidates(), 3, "the HUD-only sight counts too");
        let rep = report(&sc, "2026-12-09");
        assert!(rep.contains("EKRAN") && rep.contains("CANDIDATE") && rep.contains("EXPORTED as Shkval"));
        assert!(rep.contains("HUD-only view (Alt+F1)") && rep.contains("Drawn in the HUD-only view (Alt+F1): 2"));
        let _ = fs::remove_dir_all(&d);
        assert_eq!(anon(r"C:\Users\Fabian\Saved Games"), r"C:\Users\<user>\Saved Games");
    }

    /// DDM_ADV_SCAN=<install> cargo test --release advanced::print -- --nocapture
    #[test]
    fn print() {
        if let Ok(p) = std::env::var("DDM_ADV_SCAN") {
            println!("{}", report(&scan(Path::new(&p), Path::new("")), "test"));
        }
    }
}
