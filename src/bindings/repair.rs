//! Lost device repair: Windows gave a controller a new GUID, so DCS no longer finds the files
//! "<name> {OLD}.diff.lua". We move them to the new GUID in every aircraft (merging when a file
//! already exists for the new GUID) and fix modifiers.lua. A snapshot is taken first.

use super::lua_table::{self, Key, Value};
use super::scan::{Inventory, CATEGORIES};
use super::snapshot::{self, Snapshot};
use super::Device;
use std::fs;
use std::path::{Path, PathBuf};

type Res<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub module: String,
    pub from: PathBuf,
    pub to: PathBuf,
    /// a file already exists for the new GUID: both are merged
    pub merge: bool,
    /// commands bound in both files (the rule "old wins / new wins" decides)
    pub conflicts: Vec<String>,
    pub keys: usize,
    pub axes: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub from_name: String,
    pub from_guid: String,
    pub to_name: String,
    pub to_guid: String,
    pub moves: Vec<Move>,
    /// modifiers.lua files that mention the old GUID
    pub modifiers: Vec<PathBuf>,
}

impl Plan {
    pub fn conflicts(&self) -> usize {
        self.moves.iter().map(|m| m.conflicts.len()).sum()
    }
}

fn file_name(name: &str, guid: &str) -> String {
    format!("{name} {guid}.diff.lua")
}

fn ids(v: &Value, sec: &str) -> Vec<(String, String)> {
    v.get(sec)
        .map(|t| {
            t.entries()
                .iter()
                .filter_map(|(k, e)| match k {
                    Key::Str(s) => Some((s.clone(), e.get("name").and_then(|n| n.as_str()).unwrap_or(s).to_string())),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn plan(inv: &Inventory, from_guid: &str, to: &Device) -> Plan {
    let from_guid = from_guid.to_uppercase();
    let to_guid = to.guid.to_uppercase();
    let mut p = Plan { from_name: String::new(), from_guid: from_guid.clone(), to_name: to.name.clone(), to_guid: to_guid.clone(), moves: vec![], modifiers: vec![] };
    for m in &inv.modules {
        for f in m.files.iter().filter(|f| f.guid.as_deref() == Some(from_guid.as_str())) {
            p.from_name = f.device.clone();
            let to_path = f.path.with_file_name(file_name(&to.name, &to_guid));
            let mut mv = Move { module: m.name.clone(), from: f.path.clone(), to: to_path.clone(), merge: false, conflicts: vec![], keys: f.keys, axes: f.axes };
            // a file for the new GUID in the same category? (name may differ in case)
            let existing = m.files.iter().find(|g| g.category == f.category && g.guid.as_deref() == Some(to_guid.as_str()));
            if let Some(e) = existing {
                mv.merge = true;
                mv.to = e.path.clone();
                if let (Ok(a), Ok(b)) = (read(&f.path), read(&e.path)) {
                    for sec in ["keyDiffs", "axisDiffs"] {
                        let ib = ids(&b.root, sec);
                        for (id, name) in ids(&a.root, sec) {
                            if ib.iter().any(|(j, _)| *j == id) {
                                mv.conflicts.push(name);
                            }
                        }
                    }
                }
            }
            p.moves.push(mv);
        }
        if let Some(mp) = &m.modifiers {
            if m.modifier_guids.iter().any(|g| *g == from_guid) {
                p.modifiers.push(mp.clone());
            }
        }
    }
    p
}

fn read(p: &Path) -> Res<lua_table::LuaFile> {
    lua_table::parse(&fs::read_to_string(p).map_err(|e| e.to_string())?)
}

fn write_atomic(p: &Path, s: &str) -> Res<()> {
    let tmp = p.with_extension("ddm-tmp");
    fs::write(&tmp, s).map_err(|e| e.to_string())?;
    fs::rename(&tmp, p).map_err(|e| e.to_string())
}

/// Merge the sections of `from` into `into`. `old_wins`: a command bound in both keeps `from`'s binding.
fn merge(into: &mut Value, from: &Value, old_wins: bool) {
    for sec in ["axisDiffs", "keyDiffs"] {
        let Some(src) = from.get(sec).cloned() else { continue };
        let Value::Table(root) = into else { return };
        let pos = match root.iter().position(|(k, _)| matches!(k, Key::Str(s) if s == sec)) {
            Some(i) => i,
            None => {
                root.push((Key::Str(sec.into()), Value::Table(vec![])));
                root.len() - 1
            }
        };
        let Value::Table(dst) = &mut root[pos].1 else { continue };
        for (k, v) in src.entries() {
            match dst.iter().position(|(dk, _)| dk == k) {
                Some(i) if old_wins => dst[i].1 = v.clone(),
                Some(_) => {}
                None => dst.push((k.clone(), v.clone())),
            }
        }
        // DCS writes the commands in alphabetical order
        dst.sort_by(|a, b| key_str(&a.0).cmp(&key_str(&b.0)));
    }
    if let Value::Table(root) = into {
        root.sort_by(|a, b| key_str(&a.0).cmp(&key_str(&b.0)));
    }
}

fn key_str(k: &Key) -> String {
    match k {
        Key::Str(s) | Key::Num(s) => s.clone(),
        Key::Pos => String::new(),
    }
}

/// Apply a plan. Returns the "before repair" snapshot (restoring it undoes the repair).
pub fn apply(saved: &Path, inv: &Inventory, p: &Plan, old_wins: bool, dcs_running: bool, stamp: &str) -> Res<Snapshot> {
    if dcs_running {
        return Err("err_dcs_running".into());
    }
    if p.moves.is_empty() && p.modifiers.is_empty() {
        return Err("err_nothing".into());
    }
    // everything is read and checked before anything is written
    let mut merged: Vec<(PathBuf, String)> = vec![];
    for m in p.moves.iter().filter(|m| m.merge) {
        let a = read(&m.from).map_err(|e| format!("err_read:{}: {e}", m.from.display()))?;
        let mut b = read(&m.to).map_err(|e| format!("err_read:{}: {e}", m.to.display()))?;
        merge(&mut b.root, &a.root, old_wins);
        merged.push((m.to.clone(), lua_table::write(&b)));
    }
    let before = snapshot::create(saved, "before_repair", stamp)?;
    for m in &p.moves {
        if m.merge {
            let s = &merged.iter().find(|(t, _)| *t == m.to).unwrap().1;
            write_atomic(&m.to, s)?;
            fs::remove_file(&m.from).map_err(|e| e.to_string())?;
        } else if m.to != m.from {
            fs::rename(&m.from, &m.to).map_err(|e| e.to_string())?;
        }
    }
    // modifiers.lua: device "<name> {OLD}" -> "<new name> {NEW}"; text replacement keeps the file as DCS wrote it
    for mp in &p.modifiers {
        let s = fs::read_to_string(mp).map_err(|e| e.to_string())?;
        let mut out = s.clone();
        if !p.from_name.is_empty() && p.from_name != p.to_name {
            out = out.replace(&format!("{} {}", p.from_name, p.from_guid), &format!("{} {}", p.to_name, p.to_guid));
        }
        out = replace_ci(&out, &p.from_guid, &p.to_guid);
        if out != s {
            write_atomic(mp, &out)?;
        }
    }
    // modifier names inside the diffs ("JOY_BTN5 - Throttle - HOTAS Warthog") when the device name changed
    if !p.from_name.is_empty() && p.from_name != p.to_name {
        let pat = format!(" - {}\"", p.from_name);
        let rep = format!(" - {}\"", p.to_name);
        for m in &inv.modules {
            for cat in CATEGORIES {
                let Ok(rd) = fs::read_dir(inv.root.join(&m.name).join(cat)) else { continue };
                for e in rd.flatten() {
                    let path = e.path();
                    if let Ok(s) = fs::read_to_string(&path) {
                        if s.contains(&pat) {
                            write_atomic(&path, &s.replace(&pat, &rep))?;
                        }
                    }
                }
            }
        }
    }
    snapshot::log(saved, stamp, "repair", &[&p.from_name, &p.from_guid, &p.to_guid, &p.moves.len().to_string()]);
    Ok(before)
}

fn replace_ci(s: &str, from: &str, to: &str) -> String {
    let lo = s.to_uppercase();
    let f = from.to_uppercase();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(j) = lo[i..].find(&f) {
        out.push_str(&s[i..i + j]);
        out.push_str(to);
        i += j + f.len();
    }
    out.push_str(&s[i..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::scan;

    const OLD: &str = "{11111111-0000-0000-0000-000000000001}";
    const NEW: &str = "{AAAAAAAA-0000-0000-0000-000000000001}";

    fn diff(entries: &[(&str, &str, &str)]) -> String {
        let mut s = String::from("local diff = {\n\t[\"keyDiffs\"] = {\n");
        for (id, key, name) in entries {
            s += &format!("\t\t[\"{id}\"] = {{\n\t\t\t[\"added\"] = {{\n\t\t\t\t[1] = {{\n\t\t\t\t\t[\"key\"] = \"{key}\",\n\t\t\t\t}},\n\t\t\t}},\n\t\t\t[\"name\"] = \"{name}\",\n\t\t}},\n");
        }
        s + "\t},\n}\nreturn diff\n"
    }

    #[test]
    fn rename_merge_and_modifiers() {
        let d = std::env::temp_dir().join(format!("ddm-repair-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let saved = d.join("SG");
        let inp = scan::input_dir(&saved);
        for m in ["F-14B", "FA-18C_hornet"] {
            fs::create_dir_all(inp.join(m).join("joystick")).unwrap();
            fs::write(inp.join(m).join(format!("joystick/Throttle {OLD}.diff.lua")), diff(&[("d1", "JOY_BTN1", "Gear"), ("d2", "JOY_BTN2", "Flaps")])).unwrap();
            fs::write(inp.join(m).join("modifiers.lua"), format!("local modifiers = {{\n\t[\"JOY_BTN5 - Throttle\"] = {{\n\t\t[\"device\"] = \"Throttle {}\",\n\t}},\n}}\nreturn modifiers\n", OLD.to_lowercase())).unwrap();
        }
        // in the Hornet, DCS already created a file for the new GUID (the pilot bound one button again)
        fs::write(inp.join(format!("FA-18C_hornet/joystick/Throttle {NEW}.diff.lua")), diff(&[("d2", "JOY_BTN9", "Flaps"), ("d3", "JOY_BTN3", "Hook")])).unwrap();
        let inv = scan::scan(&saved);
        let to = Device { name: "Throttle".into(), guid: NEW.into(), product: String::new() };
        let p = plan(&inv, OLD, &to);
        assert_eq!(p.moves.len(), 2);
        assert_eq!(p.modifiers.len(), 2);
        let hornet = p.moves.iter().find(|m| m.module == "FA-18C_hornet").unwrap();
        assert!(hornet.merge && hornet.conflicts == vec!["Flaps".to_string()]);
        assert!(apply(&saved, &inv, &p, true, true, "t").is_err(), "DCS running");
        let before = apply(&saved, &inv, &p, true, false, "2026-12-06 23:30:00").unwrap();
        assert_eq!(before.reason, "before_repair");
        // F-14: simple rename, bytes unchanged
        let f14 = inp.join(format!("F-14B/joystick/Throttle {NEW}.diff.lua"));
        assert_eq!(fs::read_to_string(&f14).unwrap(), diff(&[("d1", "JOY_BTN1", "Gear"), ("d2", "JOY_BTN2", "Flaps")]));
        assert!(!inp.join(format!("F-14B/joystick/Throttle {OLD}.diff.lua")).exists());
        // Hornet: merged, old binding wins for Flaps, Hook kept
        let rows = scan::read_rows(&inp.join(format!("FA-18C_hornet/joystick/Throttle {NEW}.diff.lua"))).unwrap();
        let keys: Vec<(String, String)> = rows.iter().map(|r| (r.name.clone(), r.key.clone())).collect();
        assert!(keys.contains(&("Flaps".into(), "JOY_BTN2".into())));
        assert!(keys.contains(&("Gear".into(), "JOY_BTN1".into())));
        assert!(keys.contains(&("Hook".into(), "JOY_BTN3".into())));
        assert_eq!(rows.len(), 3);
        // modifiers.lua points to the new GUID
        let m = fs::read_to_string(inp.join("F-14B/modifiers.lua")).unwrap();
        assert!(m.contains(NEW) && !m.to_uppercase().contains(OLD));
        // undo = restore the snapshot
        snapshot::restore(&saved, &before.path, false, "t2").unwrap();
        assert!(inp.join(format!("F-14B/joystick/Throttle {OLD}.diff.lua")).exists());
        let inv2 = scan::scan(&saved);
        assert_eq!(scan::devices_in_files(&inv2, &[to]).iter().filter(|x| x.guid == OLD).count(), 1);
    }
}
