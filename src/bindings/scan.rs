//! Inventory of Saved Games\DCS\Config\Input (read only).

use super::lua_table::{self, Value};
use super::Device;
use std::fs;
use std::path::{Path, PathBuf};

pub const CATEGORIES: [&str; 5] = ["joystick", "keyboard", "mouse", "trackir", "headtracker"];

#[derive(Clone, Debug, PartialEq)]
pub struct DiffFile {
    pub module: String,
    pub category: String,
    /// device name as in the file name (e.g. "Throttle - HOTAS Warthog")
    pub device: String,
    /// "{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}" (upper case) when the file name has one
    pub guid: Option<String>,
    pub path: PathBuf,
    /// buttons/keys bound in this file (entries with "added")
    pub keys: usize,
    /// axes bound in this file
    pub axes: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModuleInput {
    pub name: String,
    pub files: Vec<DiffFile>,
    pub modifiers: Option<PathBuf>,
    /// GUIDs found anywhere in modifiers.lua
    pub modifier_guids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inventory {
    pub root: PathBuf,
    pub modules: Vec<ModuleInput>,
}

pub fn input_dir(saved: &Path) -> PathBuf {
    saved.join("Config").join("Input")
}

/// "{...}" GUIDs inside a text, normalised to upper case.
pub fn guids_in(s: &str) -> Vec<String> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i + 38 <= b.len() {
        if b[i] == b'{' && b[i + 37] == b'}' && is_guid(&s[i..i + 38]) {
            let g = s[i..i + 38].to_uppercase();
            if !out.contains(&g) {
                out.push(g);
            }
            i += 38;
        } else {
            i += 1;
        }
    }
    out
}

pub fn is_guid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 38 || b[0] != b'{' || b[37] != b'}' {
        return false;
    }
    b[1..37].iter().enumerate().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { *c == b'-' } else { c.is_ascii_hexdigit() })
}

/// "Throttle - HOTAS Warthog {GUID}.diff.lua" -> ("Throttle - HOTAS Warthog", Some(GUID))
pub fn split_name(file: &str) -> Option<(String, Option<String>)> {
    let stem = file.strip_suffix(".diff.lua")?;
    if stem.len() > 39 && stem.as_bytes()[stem.len() - 39] == b' ' && is_guid(&stem[stem.len() - 38..]) {
        return Some((stem[..stem.len() - 39].to_string(), Some(stem[stem.len() - 38..].to_uppercase())));
    }
    Some((stem.to_string(), None))
}

fn count(v: &Value, section: &str) -> usize {
    v.get(section).map(|t| t.entries().iter().filter(|(_, e)| e.get("added").is_some_and(|a| !a.entries().is_empty())).count()).unwrap_or(0)
}

pub fn read_diff(module: &str, category: &str, path: &Path) -> DiffFile {
    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (device, guid) = split_name(&file).unwrap_or((file.clone(), None));
    let mut d = DiffFile { module: module.into(), category: category.into(), device, guid, path: path.to_path_buf(), keys: 0, axes: 0, error: None };
    match fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|s| lua_table::parse(&s)) {
        Ok(f) => {
            d.keys = count(&f.root, "keyDiffs");
            d.axes = count(&f.root, "axisDiffs");
        }
        Err(e) => d.error = Some(e),
    }
    d
}

pub fn scan(saved: &Path) -> Inventory {
    let root = input_dir(saved);
    let mut inv = Inventory { root: root.clone(), modules: vec![] };
    let Ok(rd) = fs::read_dir(&root) else { return inv };
    let mut mods: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    mods.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    for m in mods {
        let name = m.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut mi = ModuleInput { name: name.clone(), ..Default::default() };
        for cat in CATEGORIES {
            let Ok(rd) = fs::read_dir(m.join(cat)) else { continue };
            let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().to_lowercase().ends_with(".diff.lua")).collect();
            files.sort();
            for f in files {
                mi.files.push(read_diff(&name, cat, &f));
            }
        }
        let mp = m.join("modifiers.lua");
        if mp.is_file() {
            mi.modifier_guids = fs::read_to_string(&mp).map(|s| guids_in(&s)).unwrap_or_default();
            mi.modifiers = Some(mp);
        }
        if !mi.files.is_empty() || mi.modifiers.is_some() {
            inv.modules.push(mi);
        }
    }
    inv
}

/// One device as seen in the files: every module that has a file for it.
#[derive(Clone, Debug, PartialEq)]
pub struct FileDevice {
    pub name: String,
    pub guid: String,
    pub modules: Vec<String>,
    pub files: usize,
    pub keys: usize,
    pub axes: usize,
    pub in_modifiers: bool,
    /// files of this device that could not be read
    pub unreadable: usize,
    pub state: DevState,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DevState {
    /// GUID of a connected device
    Connected,
    /// no connected device has this GUID; exactly one connected device has the same name
    Orphan { probable: String },
    /// no connected device has this GUID; several connected devices have the same name
    OrphanAmbiguous { candidates: Vec<String> },
    /// no connected device has this GUID nor this name (unplugged?)
    Missing,
}

pub fn devices_in_files(inv: &Inventory, connected: &[Device]) -> Vec<FileDevice> {
    let mut out: Vec<FileDevice> = vec![];
    for m in &inv.modules {
        for f in m.files.iter().filter(|f| f.guid.is_some()) {
            let g = f.guid.clone().unwrap();
            let e = match out.iter_mut().position(|d| d.guid == g) {
                Some(i) => &mut out[i],
                None => {
                    out.push(FileDevice { name: f.device.clone(), guid: g.clone(), modules: vec![], files: 0, keys: 0, axes: 0, in_modifiers: false, unreadable: 0, state: DevState::Missing });
                    out.last_mut().unwrap()
                }
            };
            if !e.modules.contains(&m.name) {
                e.modules.push(m.name.clone());
            }
            e.files += 1;
            e.unreadable += f.error.is_some() as usize;
            e.keys += f.keys;
            e.axes += f.axes;
        }
        for g in &m.modifier_guids {
            if let Some(d) = out.iter_mut().find(|d| &d.guid == g) {
                d.in_modifiers = true;
            }
        }
    }
    for d in out.iter_mut() {
        d.state = if connected.iter().any(|c| c.guid.eq_ignore_ascii_case(&d.guid)) {
            DevState::Connected
        } else {
            let same: Vec<String> = connected.iter().filter(|c| c.name == d.name).map(|c| c.guid.to_uppercase()).collect();
            match same.len() {
                0 => DevState::Missing,
                1 => DevState::Orphan { probable: same[0].clone() },
                _ => DevState::OrphanAmbiguous { candidates: same },
            }
        };
    }
    out.sort_by(|a, b| (a.state == DevState::Connected, &a.name).cmp(&(b.state == DevState::Connected, &b.name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_guids() {
        assert_eq!(split_name("Throttle - HOTAS Warthog {d2bb0f40-0e54-11e9-8001-444553540000}.diff.lua"), Some(("Throttle - HOTAS Warthog".into(), Some("{D2BB0F40-0E54-11E9-8001-444553540000}".into()))));
        assert_eq!(split_name("Keyboard.diff.lua"), Some(("Keyboard".into(), None)));
        assert_eq!(split_name("x.lua"), None);
        assert_eq!(guids_in("a {D2BB0F40-0E54-11E9-8001-444553540000} b {d2bb0f40-0e54-11e9-8001-444553540000} {bad}").len(), 1);
    }
}

/// One binding line of a .diff.lua, as a pilot reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct BindRow {
    pub axis: bool,
    /// raw key, e.g. JOY_BTN5, JOY_X, LAlt
    pub key: String,
    /// command name as DCS wrote it
    pub name: String,
    /// modifiers ("JOY_BTN5 - Throttle - HOTAS Warthog")
    pub reformers: Vec<String>,
    /// true: a default binding the pilot removed
    pub removed: bool,
    pub id: String,
}

pub fn read_rows(path: &Path) -> Result<Vec<BindRow>, String> {
    let s = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let f = lua_table::parse(&s)?;
    let mut out = vec![];
    for (sec, axis) in [("axisDiffs", true), ("keyDiffs", false)] {
        let Some(t) = f.root.get(sec) else { continue };
        for (k, e) in t.entries() {
            let id = match k {
                lua_table::Key::Str(s) => s.clone(),
                lua_table::Key::Num(n) => n.clone(),
                lua_table::Key::Pos => String::new(),
            };
            let name = e.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            for (list, removed) in [("added", false), ("removed", true)] {
                if let Some(l) = e.get(list) {
                    for (_, b) in l.entries() {
                        let key = b.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let reformers = b.get("reformers").map(|r| r.entries().iter().filter_map(|(_, v)| v.as_str().map(String::from)).collect()).unwrap_or_default();
                        out.push(BindRow { axis, key, name: name.clone(), reformers, removed, id: id.clone() });
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| (a.removed, !a.axis, key_order(&a.key)).cmp(&(b.removed, !b.axis, key_order(&b.key))));
    Ok(out)
}

/// JOY_BTN2 before JOY_BTN10.
fn key_order(k: &str) -> (String, u32, String) {
    let head: String = k.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
    let num: u32 = k[head.len()..].parse().unwrap_or(0);
    (head.clone(), num, k.to_string())
}

/// Pilot wording for a DCS key: JOY_BTN5 -> "Bouton 5", JOY_X -> "Axe X", JOY_BTN_POV1_U -> "Chapeau 1 haut".
pub fn pretty_key(k: &str, fr: bool) -> String {
    let (b, a, hat, sl) = if fr { ("Bouton", "Axe", "Chapeau", "Curseur") } else { ("Button", "Axis", "Hat", "Slider") };
    if let Some(n) = k.strip_prefix("JOY_BTN_POV") {
        let (num, dir) = n.split_once('_').unwrap_or((n, ""));
        let d = match (dir, fr) {
            ("U", true) => "haut",
            ("D", true) => "bas",
            ("L", true) => "gauche",
            ("R", true) => "droite",
            ("UL", true) => "haut-gauche",
            ("UR", true) => "haut-droite",
            ("DL", true) => "bas-gauche",
            ("DR", true) => "bas-droite",
            ("U", false) => "up",
            ("D", false) => "down",
            ("L", false) => "left",
            ("R", false) => "right",
            ("UL", false) => "up-left",
            ("UR", false) => "up-right",
            ("DL", false) => "down-left",
            ("DR", false) => "down-right",
            (o, _) => o,
        };
        return format!("{hat} {num} {d}");
    }
    if let Some(n) = k.strip_prefix("JOY_BTN") {
        return format!("{b} {n}");
    }
    if let Some(n) = k.strip_prefix("JOY_SLIDER") {
        return format!("{sl} {n}");
    }
    if let Some(n) = k.strip_prefix("JOY_") {
        return format!("{a} {n}");
    }
    k.to_string()
}

/// Readable aircraft name for a Config\Input folder.
pub fn pretty_module(folder: &str) -> String {
    let known = [
        ("FA-18C_hornet", "F/A-18C Hornet"),
        ("F-14B", "F-14B Tomcat"),
        ("F-14A-135-GR", "F-14A Tomcat"),
        ("A-10C_2", "A-10C II Tank Killer"),
        ("A-10C", "A-10C Warthog"),
        ("F-16C_50", "F-16C Viper"),
        ("AV8BNA", "AV-8B Harrier"),
        ("AH-64D_BLK_II", "AH-64D Apache"),
        ("F-15ESE", "F-15E Strike Eagle"),
        ("Ka-50", "Ka-50 Black Shark"),
        ("Ka-50_3", "Ka-50 Black Shark III"),
        ("M-2000C", "Mirage 2000C"),
        ("UH-1H", "UH-1H Huey"),
        ("Mi-8MT", "Mi-8MTV2"),
        ("JF-17", "JF-17 Thunder"),
        ("F-4E-45MC", "F-4E Phantom II"),
        ("UiLayer", "Interface (commune)"),
    ];
    known.iter().find(|(k, _)| *k == folder).map(|(_, v)| v.to_string()).unwrap_or_else(|| folder.replace('_', " "))
}
